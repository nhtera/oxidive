import AppKit

/// The bar around the camera housing (Settings, off by default, offered only
/// on a Mac that has one). Asked anew for each screen and each time the
/// screens change: on a screen without a camera housing the bar keeps its
/// usual place.
enum NotchPlace {
    static let key = "barAtNotch"
    static let changed = Notification.Name("barPlaceChanged")
    static var on: Bool { UserDefaults.standard.bool(forKey: key) }

    /// Room beside the camera, on both sides: for the mark at rest, and for
    /// the mark and Stop while a task runs.
    static let restSide: CGFloat = 34
    static let pillSide: CGFloat = 66
    /// Under the camera, for the line of the narrow shape.
    static let lip: CGFloat = 6

    /// Too little room beside the camera for a shape this much wider.
    static func tight(_ beside: CGFloat, _ side: CGFloat) -> Bool { beside < side + HangShape.ear }

    /// A screen of this Mac has one, so the setting is worth showing.
    static var offered: Bool { NSScreen.screens.contains { notch($0) != nil } }

    /// The camera housing of a screen, nil where there is none.
    static func notch(_ screen: NSScreen?) -> CGSize? {
        guard let screen else { return nil }
        return notch(width: screen.frame.width, inset: screen.safeAreaInsets.top, left: screen.auxiliaryTopLeftArea?.width, right: screen.auxiliaryTopRightArea?.width)
    }

    /// As wide as what the menu bar leaves free between its two halves.
    static func notch(width: CGFloat, inset: CGFloat, left: CGFloat?, right: CGFloat?) -> CGSize? {
        guard inset > 0, let left, let right, left > 0, right > 0 else { return nil }
        let between = width - left - right
        guard between > 40, between < width / 2 else { return nil }
        return CGSize(width: between, height: inset)
    }

    /// The window's place: its upper edge is the edge of the screen.
    static func frame(_ size: NSSize, screen: NSRect) -> NSRect {
        NSRect(x: screen.midX - size.width / 2, y: screen.maxY - size.height, width: size.width, height: size.height)
    }

    /// The pointer rests this long on the camera before the bar opens (on its
    /// way to a menu it only passes), and the bar folds this long after it left.
    static let dwell: TimeInterval = 0.3
    static let linger: TimeInterval = 1
    /// How often it looks whether the pointer is still there.
    static let look: TimeInterval = 0.1

    /// An app fills this screen: its window is as wide as the screen and goes
    /// from the menu bar's height or higher down to the edge, and no app's icon
    /// is up there. Frames count from the top left. Both are needed: a large
    /// window under the menu bar is only a point shorter, and the menu bar may
    /// hide on the desktop too. The menu bar's own window says nothing: macOS
    /// lists it as shown over a full screen app as well.
    static func filled(screen: CGRect, inset: CGFloat, windows: [(layer: Int, frame: CGRect)]) -> Bool {
        let status = Int(CGWindowLevelForKey(.statusWindow))
        if windows.contains(where: { $0.layer == status && $0.frame.height < 80 && $0.frame.width < 300 && abs($0.frame.minY - screen.minY) <= 1 && $0.frame.intersects(screen) }) { return false }
        return windows.contains {
            $0.layer == 0 && abs($0.frame.minX - screen.minX) <= 1 && $0.frame.width >= screen.width - 1
                && $0.frame.minY <= screen.minY + inset + 8 && $0.frame.maxY >= screen.maxY - 1
        }
    }

    static func filled(_ screen: NSScreen) -> Bool {
        guard let top = NSScreen.screens.first?.frame.height,
              let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] else { return false }
        let own = Int(getpid())
        let windows = list.compactMap { w -> (layer: Int, frame: CGRect)? in
            guard w[kCGWindowOwnerPID as String] as? Int != own, let layer = w[kCGWindowLayer as String] as? Int,
                  let b = w[kCGWindowBounds as String] as? NSDictionary, let r = CGRect(dictionaryRepresentation: b as CFDictionary) else { return nil }
            return (layer, r)
        }
        let f = screen.frame
        return filled(screen: CGRect(x: f.minX, y: top - f.maxY, width: f.width, height: f.height), inset: screen.safeAreaInsets.top, windows: windows)
    }

    /// Where the small pill is drawn, for the question whether it is in the way.
    static func pill(screen: NSRect, notch: CGSize, narrow: Bool = false) -> NSRect {
        frame(narrow ? NSSize(width: notch.width, height: notch.height + lip) : NSSize(width: notch.width + 2 * pillSide, height: notch.height), screen: screen)
    }

    // MARK: what sits beside the camera

    /// Room between the camera and the nearest of these, on the tighter side:
    /// the bar has its middle at the camera. Frames count from the top left.
    /// What lies across the camera is no menu: the bar itself, or an icon for
    /// which macOS has no room.
    static func beside(screen: CGRect, notch: CGSize, items: [CGRect]) -> CGFloat {
        let camera = CGRect(x: screen.midX - notch.width / 2, y: screen.minY, width: notch.width, height: notch.height)
        return items.filter {
            $0.width > 0 && $0.height > 0 && $0.height <= notch.height + 8 && $0.minX >= screen.minX && $0.maxX <= screen.maxX
                && $0.intersects(CGRect(x: screen.minX, y: screen.minY, width: screen.width, height: notch.height))
                && !$0.intersects(camera.insetBy(dx: 2, dy: 0))
        }
        .map { max(0, $0.midX > camera.midX ? $0.minX - camera.maxX : camera.minX - $0.maxX) }
        .min() ?? .infinity
    }

    /// The status icons of every app, and the menus of the app in front. Asks
    /// that app, which may be slow to answer: not on the main thread.
    static func items(front: pid_t?) -> [CGRect] {
        let status = Int(CGWindowLevelForKey(.statusWindow))
        let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
        var found = list.compactMap { w -> CGRect? in
            guard w[kCGWindowLayer as String] as? Int == status, let b = w[kCGWindowBounds as String] as? NSDictionary else { return nil }
            return CGRect(dictionaryRepresentation: b as CFDictionary)
        }
        guard let front, front != getpid() else { return found }
        let app = AXUIElementCreateApplication(front)
        AXUIElementSetMessagingTimeout(app, 0.25)
        var bar: AnyObject?, menus: AnyObject?
        guard AXUIElementCopyAttributeValue(app, kAXMenuBarAttribute as CFString, &bar) == .success, let bar, CFGetTypeID(bar) == AXUIElementGetTypeID() else { return found }
        AXUIElementSetMessagingTimeout(bar as! AXUIElement, 0.25)
        guard AXUIElementCopyAttributeValue(bar as! AXUIElement, kAXChildrenAttribute as CFString, &menus) == .success, let menus = menus as? [AXUIElement] else { return found }
        for m in menus {
            AXUIElementSetMessagingTimeout(m, 0.25)
            var p: AnyObject?, s: AnyObject?
            // It stopped answering: what is known so far has to do.
            guard AXUIElementCopyAttributeValue(m, kAXPositionAttribute as CFString, &p) == .success,
                  AXUIElementCopyAttributeValue(m, kAXSizeAttribute as CFString, &s) == .success,
                  let p, let s, CFGetTypeID(p) == AXValueGetTypeID(), CFGetTypeID(s) == AXValueGetTypeID() else { break }
            var r = CGRect.zero
            AXValueGetValue(p as! AXValue, .cgPoint, &r.origin)
            AXValueGetValue(s as! AXValue, .cgSize, &r.size)
            found.append(r)
        }
        return found
    }
}
