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

    /// Where the small pill is drawn, for the question whether it is in the way.
    static func pill(screen: NSRect, notch: CGSize) -> NSRect {
        frame(NSSize(width: notch.width + 2 * pillSide, height: notch.height), screen: screen)
    }
}
