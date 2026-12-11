import UIKit

@_silgen_name("photolight_slider_event")
private func photolightSliderEvent(_ id: UnsafePointer<CChar>, _ value: Double, _ phase: UInt32)

private final class PhotoLightSliderTarget: NSObject {
    let controlID: String

    init(controlID: String) {
        self.controlID = controlID
    }

    @objc func began(_ sender: UISlider) { send(sender, phase: 0) }
    @objc func changed(_ sender: UISlider) { send(sender, phase: 1) }
    @objc func committed(_ sender: UISlider) { send(sender, phase: 2) }
    @objc func cancelled(_ sender: UISlider) { send(sender, phase: 3) }

    private func send(_ sender: UISlider, phase: UInt32) {
        controlID.withCString { photolightSliderEvent($0, Double(sender.value), phase) }
    }
}

private var photoLightSliders: [String: UISlider] = [:]
private var photoLightSliderTargets: [String: PhotoLightSliderTarget] = [:]
private var photoLightSeenSliders: Set<String> = []

private func photoLightKeyWindow() -> UIWindow? {
    UIApplication.shared.connectedScenes
        .compactMap { $0 as? UIWindowScene }
        .flatMap { $0.windows }
        .first { $0.isKeyWindow }
}

/// A clear thumb of the size the frame maths below assumes. egui paints the visible thumb at the
/// value it is given, so the two can never be seen apart; UIKit only tracks the touch.
private func photoLightThumbImage() -> UIImage {
    UIGraphicsImageRenderer(size: CGSize(width: 24, height: 24)).image { _ in }
}

/// Start a synchronization pass. Controls not seen by the end of the pass are hidden.
@_cdecl("photolight_begin_native_slider_frame")
public func photoLightBeginNativeSliderFrame() {
    photoLightSeenSliders.removeAll(keepingCapacity: true)
}

/// UIKit owns touch tracking for each visible slider; egui still paints its track, thumb and value.
/// `minimum`, `maximum` and `value` are positions along the painted track (0 to 1), so a track with
/// a curved scale (Kelvin) moves with the finger; Rust maps them back to values.
@_cdecl("photolight_sync_native_slider")
public func photoLightSyncNativeSlider(
    _ id: UnsafePointer<CChar>,
    _ minimum: Double,
    _ maximum: Double,
    _ value: Double,
    _ x: Float,
    _ y: Float,
    _ width: Float,
    _ trackY: Float,
    _ enabled: Int32
) {
    guard minimum.isFinite, maximum.isFinite, value.isFinite,
          x.isFinite, y.isFinite, width.isFinite, trackY.isFinite,
          width > 0, maximum > minimum,
          let window = photoLightKeyWindow() else { return }

    let controlID = String(cString: id)
    photoLightSeenSliders.insert(controlID)

    let slider: UISlider
    if let existing = photoLightSliders[controlID] {
        slider = existing
    } else {
        slider = UISlider(frame: .zero)
        slider.minimumTrackTintColor = .clear
        slider.maximumTrackTintColor = .clear
        slider.backgroundColor = .clear
        slider.isOpaque = false
        slider.isContinuous = true
        slider.setThumbImage(photoLightThumbImage(), for: .normal)
        slider.setThumbImage(photoLightThumbImage(), for: .highlighted)

        let target = PhotoLightSliderTarget(controlID: controlID)
        slider.addTarget(target, action: #selector(PhotoLightSliderTarget.began(_:)), for: .touchDown)
        slider.addTarget(target, action: #selector(PhotoLightSliderTarget.changed(_:)), for: .valueChanged)
        slider.addTarget(target, action: #selector(PhotoLightSliderTarget.committed(_:)), for: [.touchUpInside, .touchUpOutside])
        slider.addTarget(target, action: #selector(PhotoLightSliderTarget.cancelled(_:)), for: .touchCancel)
        photoLightSliderTargets[controlID] = target
        photoLightSliders[controlID] = slider
    }

    if slider.superview !== window {
        slider.removeFromSuperview()
        window.addSubview(slider)
    }

    // Centre the UIKit control on the actual painted track, not the enclosing semantic widget.
    // Extend its frame by half a thumb at each end so the travel matches egui's track endpoints.
    slider.frame = CGRect(
        x: CGFloat(x) - 12,
        y: CGFloat(trackY) - 22,
        width: CGFloat(width) + 24,
        height: 44
    )
    slider.minimumValue = Float(minimum)
    slider.maximumValue = Float(maximum)
    if !slider.isTracking {
        slider.setValue(Float(value), animated: false)
    }
    slider.isEnabled = enabled != 0
    slider.isUserInteractionEnabled = enabled != 0
    slider.isHidden = enabled == 0
}

/// Hide sliders that are no longer part of the visible panel.
@_cdecl("photolight_finish_native_slider_frame")
public func photoLightFinishNativeSliderFrame() {
    for (id, slider) in photoLightSliders where !photoLightSeenSliders.contains(id) {
        if slider.isTracking {
            photoLightSliderTargets[id]?.cancelled(slider)
        }
        slider.isHidden = true
    }
}

// MARK: - Apple Pencil hover

@_silgen_name("photolight_hover")
private func photolightHover(_ x: Float, _ y: Float, _ phase: UInt32)

private final class PhotoLightHoverTarget: NSObject, UIGestureRecognizerDelegate {
    @objc func hovered(_ recognizer: UIHoverGestureRecognizer) {
        switch recognizer.state {
        case .began, .changed:
            let point = recognizer.location(in: recognizer.view)
            photolightHover(Float(point.x), Float(point.y), 1)
        default:
            photolightHover(0, 0, 0)
        }
    }

    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldRecognizeSimultaneouslyWith otherGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        true
    }
}

private var photoLightHoverTarget: PhotoLightHoverTarget?

/// Report Apple Pencil (and pointer) hover over the whole window as pointer movement.
/// Attached to the window, not the winit view, so it also covers the slider controls above it.
@_cdecl("photolight_attach_hover")
public func photoLightAttachHover() -> Bool {
    if photoLightHoverTarget != nil { return true }
    guard let window = photoLightKeyWindow() else { return false }
    let target = PhotoLightHoverTarget()
    let recognizer = UIHoverGestureRecognizer(target: target, action: #selector(PhotoLightHoverTarget.hovered(_:)))
    recognizer.delegate = target
    recognizer.cancelsTouchesInView = false
    window.addGestureRecognizer(recognizer)
    photoLightHoverTarget = target
    return true
}

// MARK: - Safe area

private typealias PhotoLightInsetsGetter = @convention(c) (AnyObject, Selector) -> UIEdgeInsets
private var photoLightOriginalInsets: PhotoLightInsetsGetter?

/// winit sizes the drawable to the safe area but lays egui out over the whole window, so the picture is
/// stretched over the screen and drifts away from where touches land (and from the UIKit controls
/// above it). Report no safe area to winit, so drawable, layout and touches all use the whole window,
/// and hand the real insets to egui, which keeps the app clear of the home indicator itself.
@_cdecl("photolight_install_safe_area_hook")
public func photoLightInstallSafeAreaHook() -> Bool {
    if photoLightOriginalInsets != nil { return true }
    guard let window = photoLightKeyWindow(),
          let windowClass = object_getClass(window),
          String(cString: class_getName(windowClass)) != "UIWindow" else { return false }
    let selector = #selector(getter: UIView.safeAreaInsets)
    guard let original = class_getMethodImplementation(windowClass, selector) else { return false }
    let block: @convention(block) (AnyObject) -> UIEdgeInsets = { _ in .zero }
    let replacement = imp_implementationWithBlock(block as Any)
    guard class_addMethod(windowClass, selector, replacement, "{UIEdgeInsets=dddd}@:") else { return false }
    photoLightOriginalInsets = unsafeBitCast(original, to: PhotoLightInsetsGetter.self)
    // Make winit measure again, so its next resize event configures the full-size drawable.
    window.setNeedsLayout()
    window.rootViewController?.view.setNeedsLayout()
    return true
}

/// The window's real safe-area inset on one edge: 0 top, 1 left, 2 bottom, 3 right.
@_cdecl("photolight_safe_area_inset")
public func photoLightSafeAreaInset(_ edge: Int32) -> Float {
    guard let window = photoLightKeyWindow() else { return 0 }
    let insets: UIEdgeInsets
    if let original = photoLightOriginalInsets {
        insets = original(window, #selector(getter: UIView.safeAreaInsets))
    } else {
        insets = window.safeAreaInsets
    }
    switch edge {
    case 0: return Float(insets.top)
    case 1: return Float(insets.left)
    case 2: return Float(insets.bottom)
    default: return Float(insets.right)
    }
}

// MARK: - Numeric keypad

@_silgen_name("photolight_keyboard_done")
private func photolightKeyboardDone()

private var photoLightNumericKeyboard = false
private var photoLightKeyboardHooked = false

/// The bar above the number pad: the pad has no minus key, so it carries one, and a Done key.
private final class PhotoLightKeyboardBar: NSObject {
    let toolbar: UIToolbar = {
        let bar = UIToolbar(frame: CGRect(x: 0, y: 0, width: 320, height: 44))
        bar.autoresizingMask = .flexibleWidth
        return bar
    }()
    weak var view: UIView?

    override init() {
        super.init()
        let minus = UIBarButtonItem(title: "\u{2212}", style: .plain, target: self, action: #selector(minus))
        let space = UIBarButtonItem(barButtonSystemItem: .flexibleSpace, target: nil, action: nil)
        let done = UIBarButtonItem(title: "Done", style: .done, target: self, action: #selector(done))
        toolbar.items = [minus, space, done]
    }

    @objc func minus() {
        _ = view?.perform(Selector(("insertText:")), with: "-")
    }

    @objc func done() {
        photolightKeyboardDone()
    }
}

private let photoLightKeyboardBar = PhotoLightKeyboardBar()

private func photoLightTextView() -> UIView? {
    photoLightKeyWindow()?.rootViewController?.view
}

/// Show the decimal pad (with a minus and Done bar) instead of the full keyboard while a number is
/// being edited. winit's view has no keyboard type of its own, so the two answers are added to its
/// class. Returns false until that has been possible; call again on a later frame.
@_cdecl("photolight_set_numeric_keyboard")
public func photoLightSetNumericKeyboard(_ numeric: Bool) -> Bool {
    guard let view = photoLightTextView() else { return false }
    if !photoLightKeyboardHooked {
        guard let viewClass = object_getClass(view) else { return false }
        let typeBlock: @convention(block) (AnyObject) -> Int = { _ in photoLightNumericKeyboard ? 8 : 0 }
        let accessoryBlock: @convention(block) (AnyObject) -> AnyObject? = { _ in
            photoLightNumericKeyboard ? photoLightKeyboardBar.toolbar : nil
        }
        // 8 is UIKeyboardType.decimalPad, 0 is .default
        _ = class_addMethod(viewClass, #selector(getter: UITextInputTraits.keyboardType), imp_implementationWithBlock(typeBlock as Any), "q@:")
        _ = class_addMethod(viewClass, #selector(getter: UIResponder.inputAccessoryView), imp_implementationWithBlock(accessoryBlock as Any), "@@:")
        photoLightKeyboardHooked = true
    }
    photoLightKeyboardBar.view = view
    if photoLightNumericKeyboard != numeric {
        photoLightNumericKeyboard = numeric
        if view.isFirstResponder { view.reloadInputViews() }
    }
    return true
}
