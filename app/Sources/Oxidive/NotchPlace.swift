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
    static let dwell: TimeInterval = 0.2
    static let linger: TimeInterval = 1

    /// An app fills this screen: its window is as wide as the screen and goes
    /// from the camera down to the edge, and there is no menu bar. Frames count
    /// from the top left. Both are needed: a large window under the menu bar is
    /// only a point or so shorter, and the menu bar may hide on the desktop too.
    static func filled(screen: CGRect, inset: CGFloat, windows: [(layer: Int, frame: CGRect)]) -> Bool {
        let menu = Int(CGWindowLevelForKey(.mainMenuWindow))
        if windows.contains(where: { $0.layer == menu && $0.frame.height < 80 && $0.frame.width >= screen.width - 1 && $0.frame.intersects(screen) }) { return false }
        return windows.contains {
            $0.layer == 0 && abs($0.frame.minX - screen.minX) <= 1 && $0.frame.width >= screen.width - 1
                && $0.frame.minY <= screen.minY + inset + 1 && $0.frame.maxY >= screen.maxY - 1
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
    static func pill(screen: NSRect, notch: CGSize) -> NSRect {
        frame(NSSize(width: notch.width + 2 * pillSide, height: notch.height), screen: screen)
    }
}
