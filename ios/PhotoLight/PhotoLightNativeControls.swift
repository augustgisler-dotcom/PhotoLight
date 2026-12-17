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

/// A small number pad that floats beside the number being edited, with a pointer at it: digits, a
/// decimal point, a minus, Delete and Done. Keys type into winit's view as the keyboard would.
private final class PhotoLightNumberPad: UIView, UIInputViewAudioFeedback {
    weak var target: UIView?
    var enableInputClicksWhenVisible: Bool { true }

    private let arrow = UIView()
    private static let size = CGSize(width: 304, height: 256)
    private static let color = UIColor { $0.userInterfaceStyle == .dark ? UIColor(white: 0.18, alpha: 1) : UIColor(white: 0.97, alpha: 1) }
    private static let rows: [[String]] = [
        ["7", "8", "9", "\u{232B}"],
        ["4", "5", "6", "\u{2212}"],
        ["1", "2", "3", "Done"],
        ["0", ".", ",", ""],
    ]

    init() {
        super.init(frame: CGRect(origin: .zero, size: PhotoLightNumberPad.size))
        backgroundColor = PhotoLightNumberPad.color
        layer.cornerRadius = 16
        layer.shadowColor = UIColor.black.cgColor
        layer.shadowOpacity = 0.35
        layer.shadowRadius = 14
        layer.shadowOffset = CGSize(width: 0, height: 4)

        arrow.backgroundColor = PhotoLightNumberPad.color
        arrow.bounds = CGRect(x: 0, y: 0, width: 16, height: 16)
        arrow.layer.cornerRadius = 2
        arrow.transform = CGAffineTransform(rotationAngle: .pi / 4)
        addSubview(arrow)

        let grid = UIStackView()
        grid.axis = .vertical
        grid.distribution = .fillEqually
        grid.spacing = 8
        grid.frame = bounds.insetBy(dx: 12, dy: 12)
        grid.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        for row in PhotoLightNumberPad.rows {
            let line = UIStackView()
            line.axis = .horizontal
            line.distribution = .fillEqually
            line.spacing = 8
            for key in row {
                line.addArrangedSubview(key.isEmpty ? UIView() : makeKey(key))
            }
            grid.addArrangedSubview(line)
        }
        addSubview(grid)
    }

    required init?(coder: NSCoder) { nil }

    /// Put the pad beside `field` (the number being edited, in window points): left of it for a field
    /// in a right-hand panel, else below it, else above, with its pointer on the field.
    func place(field: CGRect, in window: UIWindow) {
        let size = PhotoLightNumberPad.size
        let width = window.bounds.width
        let height = window.bounds.height
        let gap: CGFloat = 14
        enum Side { case left, below, above }
        var side = Side.below
        var origin = CGPoint.zero
        if field.midX > width * 0.55 && field.minX - size.width - gap >= 8 {
            side = .left
            origin = CGPoint(x: field.minX - size.width - gap, y: field.midY - size.height / 2)
        } else if field.maxY + gap + size.height <= height - 8 {
            origin = CGPoint(x: field.midX - size.width / 2, y: field.maxY + gap)
        } else {
            side = .above
            origin = CGPoint(x: field.midX - size.width / 2, y: field.minY - gap - size.height)
        }
        origin.x = min(max(origin.x, 8), max(8, width - size.width - 8))
        origin.y = min(max(origin.y, 8), max(8, height - size.height - 8))
        frame = CGRect(origin: origin, size: size)
        switch side {
        case .left:
            arrow.center = CGPoint(x: size.width, y: min(max(field.midY - origin.y, 28), size.height - 28))
        case .below:
            arrow.center = CGPoint(x: min(max(field.midX - origin.x, 28), size.width - 28), y: 0)
        case .above:
            arrow.center = CGPoint(x: min(max(field.midX - origin.x, 28), size.width - 28), y: size.height)
        }
    }

    private func makeKey(_ title: String) -> UIButton {
        let done = title == "Done"
        var config = UIButton.Configuration.filled()
        config.title = title
        config.baseBackgroundColor = done ? .tintColor : .secondarySystemFill
        config.baseForegroundColor = done ? .white : .label
        config.cornerStyle = .medium
        config.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: 2, bottom: 0, trailing: 2)
        config.titleLineBreakMode = .byClipping
        config.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { attributes in
            var attributes = attributes
            attributes.font = UIFont.systemFont(ofSize: done ? 16 : 24, weight: done ? .semibold : .regular)
            return attributes
        }
        let button = UIButton(configuration: config)
        button.accessibilityLabel = title == "\u{232B}" ? "Delete" : title == "\u{2212}" ? "Minus" : title
        button.addAction(UIAction { [weak self] _ in self?.press(title) }, for: .touchUpInside)
        return button
    }

    private func press(_ key: String) {
        UIDevice.current.playInputClick()
        switch key {
        case "\u{232B}": _ = target?.perform(Selector(("deleteBackward")))
        case "\u{2212}": _ = target?.perform(Selector(("insertText:")), with: "-")
        case "Done": photolightKeyboardDone()
        default: _ = target?.perform(Selector(("insertText:")), with: key)
        }
    }
}

private let photoLightNumberPad = PhotoLightNumberPad()
/// An input view with nothing in it: the keyboard stays down while the number pad is up.
private let photoLightNoKeyboard = UIView(frame: .zero)

private func photoLightTextView() -> UIView? {
    photoLightKeyWindow()?.rootViewController?.view
}

/// Show the number pad beside the number being edited (the rectangle, in window points), and no
/// keyboard, while `numeric`; take both away otherwise. winit's view has no input view of its own, so
/// one is added to its class. Returns false until that has been possible; call again on a later frame.
@_cdecl("photolight_set_numeric_keyboard")
public func photoLightSetNumericKeyboard(_ numeric: Bool, _ x: Float, _ y: Float, _ width: Float, _ height: Float) -> Bool {
    guard let view = photoLightTextView(), let window = photoLightKeyWindow() else { return false }
    if !photoLightKeyboardHooked {
        guard let viewClass = object_getClass(view) else { return false }
        let inputBlock: @convention(block) (AnyObject) -> AnyObject? = { _ in
            photoLightNumericKeyboard ? photoLightNoKeyboard : nil
        }
        _ = class_addMethod(viewClass, #selector(getter: UIResponder.inputView), imp_implementationWithBlock(inputBlock as Any), "@@:")
        photoLightKeyboardHooked = true
    }
    photoLightNumberPad.target = view
    if photoLightNumericKeyboard != numeric {
        photoLightNumericKeyboard = numeric
        if view.isFirstResponder { view.reloadInputViews() }
    }
    if numeric {
        photoLightNumberPad.place(field: CGRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(width), height: CGFloat(height)), in: window)
        if photoLightNumberPad.superview !== window { window.addSubview(photoLightNumberPad) }
        window.bringSubviewToFront(photoLightNumberPad)
    } else {
        photoLightNumberPad.removeFromSuperview()
    }
    return true
}

// MARK: - Low-memory mode

@_silgen_name("photolight_low_memory_answer")
private func photolightLowMemoryAnswer(_ on: Bool)

@_silgen_name("photolight_toggle_low_memory")
private func photolightToggleLowMemory()

private let photoLightLowMemoryKey = "lowMemoryMode"
private let photoLightLowMemoryShortcut = "com.augustgisler.photolight.lowMemory"

/// 1 on, 0 off, -1 not chosen yet.
@_cdecl("photolight_low_memory_state")
public func photoLightLowMemoryState() -> Int32 {
    let defaults = UserDefaults.standard
    guard defaults.object(forKey: photoLightLowMemoryKey) != nil else { return -1 }
    return defaults.bool(forKey: photoLightLowMemoryKey) ? 1 : 0
}

@_cdecl("photolight_save_low_memory")
public func photoLightSaveLowMemory(_ on: Bool) {
    UserDefaults.standard.set(on, forKey: photoLightLowMemoryKey)
}

private func photoLightTopViewController() -> UIViewController? {
    var top = photoLightKeyWindow()?.rootViewController
    while let presented = top?.presentedViewController { top = presented }
    return top
}

/// The first-launch question. Returns false when it cannot be shown yet.
@_cdecl("photolight_ask_low_memory")
public func photoLightAskLowMemory() -> Bool {
    guard let top = photoLightTopViewController(), top.viewIfLoaded?.window != nil else { return false }
    let alert = UIAlertController(
        title: "Low-memory mode",
        message: "Runs exports one photo at a time and keeps fewer photos in memory, so iPadOS is less likely to close PhotoLight on an iPad with little RAM. It is slower. You can change it later in Settings, under Performance, or by touching and holding the app icon.",
        preferredStyle: .alert
    )
    alert.addAction(UIAlertAction(title: "Turn On", style: .default) { _ in photolightLowMemoryAnswer(true) })
    alert.addAction(UIAlertAction(title: "Not Now", style: .cancel) { _ in photolightLowMemoryAnswer(false) })
    top.present(alert, animated: true)
    return true
}

/// The app icon's touch-and-hold action, titled for what it would do.
@_cdecl("photolight_update_shortcut")
public func photoLightUpdateShortcut(_ on: Bool) {
    let item = UIApplicationShortcutItem(
        type: photoLightLowMemoryShortcut,
        localizedTitle: on ? "Turn Off Low-Memory Mode" : "Turn On Low-Memory Mode",
        localizedSubtitle: nil,
        icon: UIApplicationShortcutIcon(systemImageName: "memorychip"),
        userInfo: nil
    )
    UIApplication.shared.shortcutItems = [item]
}

/// Called by the scene delegate for a quick action; true when it was ours.
func photoLightHandleShortcut(_ item: UIApplicationShortcutItem) -> Bool {
    guard item.type == photoLightLowMemoryShortcut else { return false }
    photolightToggleLowMemory()
    return true
}

// MARK: - Clock and battery

private let photoLightTimeFormatter: DateFormatter = {
    let formatter = DateFormatter()
    formatter.dateStyle = .none
    formatter.timeStyle = .short
    return formatter
}()

/// The time for the top bar, in the person's own style (12 or 24 hour), as UTF-8 into the
/// buffer; returns how many bytes were written.
@_cdecl("photolight_status_text")
public func photoLightStatusText(_ buffer: UnsafeMutablePointer<UInt8>, _ capacity: Int32) -> Int32 {
    let now = Date()
    let text = photoLightTimeFormatter.string(from: now)
    let bytes = Array(text.utf8)
    let count = min(bytes.count, Int(capacity))
    for index in 0..<count { buffer[index] = bytes[index] }
    return Int32(count)
}

@_silgen_name("photolight_battery_changed")
private func photolightBatteryChanged()

private var batteryWatching = false

/// Turns battery monitoring on once, and tells the app whenever the system reports a new level or state,
/// so the readout follows the battery instead of waiting for the next timed read.
private func photoLightWatchBattery() {
    guard !batteryWatching else { return }
    batteryWatching = true
    UIDevice.current.isBatteryMonitoringEnabled = true
    let names: [Notification.Name] = [
        UIDevice.batteryLevelDidChangeNotification,
        UIDevice.batteryStateDidChangeNotification,
        UIApplication.didBecomeActiveNotification,
    ]
    for name in names {
        NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { _ in
            photolightBatteryChanged()
        }
    }
}

/// The battery's charge, 0 to 100, or -1 when the device does not say.
@_cdecl("photolight_battery_percent")
public func photoLightBatteryPercent() -> Int32 {
    photoLightWatchBattery()
    let level = UIDevice.current.batteryLevel
    return level < 0 ? -1 : Int32((level * 100).rounded())
}

@_cdecl("photolight_battery_charging")
public func photoLightBatteryCharging() -> Bool {
    photoLightWatchBattery()
    let state = UIDevice.current.batteryState
    return state == .charging || state == .full
}
