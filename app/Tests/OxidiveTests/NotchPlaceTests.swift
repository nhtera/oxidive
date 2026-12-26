import AppKit
import QuartzCore
import XCTest
@testable import Oxidive

/// The bar around the camera: which one, and where.
@MainActor
final class NotchPlaceTests: XCTestCase {
    private let screen = NSRect(x: 0, y: 0, width: 1512, height: 982)
    private let notch = CGSize(width: 185, height: 32)

    func testTheCameraIsFoundByItself() {
        XCTAssertEqual(NotchPlace.notch(width: 1512, inset: 32, left: 663, right: 664), notch)
        XCTAssertNil(NotchPlace.notch(width: 1920, inset: 0, left: nil, right: nil), "another screen")
        XCTAssertNil(NotchPlace.notch(width: 1512, inset: 32, left: nil, right: nil), "macOS does not say where")
        XCTAssertNil(NotchPlace.notch(width: 1512, inset: 32, left: 756, right: 756), "nothing between")
    }

    func testItHangsFromTheEdge() {
        let f = NotchPlace.frame(NSSize(width: 508, height: 100), screen: screen)
        XCTAssertEqual(f.maxY, screen.maxY)
        XCTAssertEqual(f.midX, screen.midX)
        XCTAssertEqual(NotchPlace.frame(NSSize(width: 508, height: 100), screen: NSRect(x: -1512, y: 200, width: 1512, height: 982)).midX, -756, "a screen to the left")
    }

    func testThePillKnowsWhatItCovers() {
        let pill = NotchPlace.pill(screen: screen, notch: notch)
        XCTAssertTrue(pill.intersects(NSRect(x: 620, y: 960, width: 20, height: 16)), "a menu beside the camera")
        XCTAssertFalse(pill.intersects(NSRect(x: 40, y: 960, width: 20, height: 16)))
        XCTAssertFalse(pill.intersects(NSRect(x: 740, y: 900, width: 20, height: 16)), "a tab under it")
    }

    func testTheRoomBesideTheCameraIsMeasured() {
        let s = CGRect(x: 0, y: 0, width: 1512, height: 982)
        let room = { (items: [CGRect]) in NotchPlace.beside(screen: s, notch: self.notch, items: items) }
        // The camera goes from 663.5 to 848.5.
        XCTAssertEqual(room([]), .infinity)
        XCTAssertEqual(room([CGRect(x: 868.5, y: 0, width: 30, height: 32), CGRect(x: 1000, y: 0, width: 30, height: 32)]), 20, "the nearest icon")
        XCTAssertEqual(room([CGRect(x: 590, y: 0, width: 60, height: 32), CGRect(x: 1000, y: 0, width: 30, height: 32)]), 13.5, "a menu on the left")
        XCTAssertEqual(room([CGRect(x: 847.5, y: 0, width: 30, height: 32)]), 0, "right beside it, give or take a point")
        XCTAssertEqual(room([CGRect(x: 502, y: 0, width: 508, height: 38)]), .infinity, "the bar itself")
        XCTAssertEqual(room([CGRect(x: 740, y: 0, width: 30, height: 32)]), .infinity, "an icon behind the camera")
        XCTAssertEqual(room([CGRect(x: 860, y: 0, width: 300, height: 400)]), .infinity, "an open panel, no icon")
        XCTAssertEqual(room([CGRect(x: 860, y: 100, width: 30, height: 24)]), .infinity, "not in the menu bar")
        XCTAssertEqual(room([CGRect(x: 2380, y: 0, width: 30, height: 32)]), .infinity, "another screen")
    }

    func testTheShapeIsNarrowOnlyWhereItWouldCoverSomething() {
        let s = Store()
        s.beside = 0
        s.resting = true
        XCTAssertFalse(s.narrow, "no camera")
        s.notch = notch
        XCTAssertTrue(s.narrow)
        s.beside = 44
        XCTAssertFalse(s.narrow, "the mark fits")
        s.resting = false
        XCTAssertFalse(s.narrow, "the open bar")
        s.beginTask("x")
        s.compact = true
        XCTAssertTrue(s.narrow, "the pill does not")
        s.widened = true
        XCTAssertFalse(s.narrow, "the pointer is on it")
        s.widened = false
        s.phase = .holding
        s.hold = "Send?"
        XCTAssertFalse(s.narrow, "a question is never hidden")
        let beside = NSRect(x: 850, y: 960, width: 20, height: 16)
        XCTAssertTrue(NotchPlace.pill(screen: screen, notch: notch).intersects(beside))
        XCTAssertFalse(NotchPlace.pill(screen: screen, notch: notch, narrow: true).intersects(beside), "the task can click there")
    }

    func testAnAppThatFillsTheScreenIsTold() {
        let s = CGRect(x: 0, y: 0, width: 1512, height: 982), menu = Int(CGWindowLevelForKey(.mainMenuWindow))
        let full = (layer: 0, frame: CGRect(x: 0, y: 32, width: 1512, height: 950))
        XCTAssertTrue(NotchPlace.filled(screen: s, inset: 32, windows: [full]))
        XCTAssertTrue(NotchPlace.filled(screen: s, inset: 32, windows: [(layer: 0, frame: s)]), "it also uses the room beside the camera")
        // As macOS 15 lists them on a 14-inch MacBook Pro.
        let bar = (layer: menu, frame: CGRect(x: 0, y: 0, width: 1512, height: 37)), icon = (layer: 25, frame: CGRect(x: 932, y: 0, width: 38, height: 37))
        let under = (layer: 0, frame: CGRect(x: 0, y: 37, width: 1512, height: 945))
        XCTAssertTrue(NotchPlace.filled(screen: s, inset: 32, windows: [bar, under]), "the menu bar's window stays in the list")
        XCTAssertFalse(NotchPlace.filled(screen: s, inset: 32, windows: [bar, icon, under]), "the icons are there: a desktop")
        XCTAssertTrue(NotchPlace.filled(screen: s, inset: 32, windows: [bar, (layer: 25, frame: CGRect(x: 507, y: 862, width: 499, height: 40)), under]), "a panel lower down is no icon")
        XCTAssertFalse(NotchPlace.filled(screen: s, inset: 32, windows: [(layer: 0, frame: CGRect(x: 0, y: 32, width: 1512, height: 870))]), "above the Dock")
        XCTAssertFalse(NotchPlace.filled(screen: s, inset: 32, windows: [(layer: 25, frame: s)]), "an overlay, no app")
        XCTAssertFalse(NotchPlace.filled(screen: s, inset: 32, windows: []))
        XCTAssertFalse(NotchPlace.filled(screen: s.offsetBy(dx: 1512, dy: 0), inset: 32, windows: [full]), "another screen")
    }

    func testTheMovingShapeHidesItsUpperCorners() {
        let r = NSRect(x: 600, y: 900, width: 300, height: 82)
        XCTAssertEqual(BarMorph.outline(r, hung: false).rect, r)
        let hung = BarMorph.outline(r, hung: true)
        XCTAssertEqual(hung.rect.minY, r.minY)
        XCTAssertGreaterThanOrEqual(hung.rect.maxY - r.maxY, hung.radius)
        XCTAssertEqual(BarMorph.outline(NSRect(x: 0, y: 0, width: 38, height: 38), hung: false).radius, 19)
    }

    /// A bar that comes up before the shape reaches all of it has a grey rim.
    func testTheBarWaitsForAllOfTheShape() {
        let bar = NSRect(x: 100, y: 100, width: 388, height: 81)
        XCTAssertTrue(BarMorph.covers(bar.insetBy(dx: -3, dy: -3), bar))
        XCTAssertTrue(BarMorph.covers(bar.insetBy(dx: 0.5, dy: 0.5), bar))
        XCTAssertFalse(BarMorph.covers(bar.insetBy(dx: 2, dy: 0), bar))
        XCTAssertFalse(BarMorph.covers(bar.insetBy(dx: 0, dy: 2), bar))
        XCTAssertFalse(BarMorph.covers(NSRect(x: 158, y: 119, width: 272, height: 63), bar))
        XCTAssertTrue(BarMorph().covers(bar), "nothing moves: nothing to wait for")
    }

    /// The shape has reached all of the bar before the bar comes up anyway.
    func testTheShapeIsThereInTime() {
        for (time, away) in [(0.26, 58.0), (0.26, 101), (0.34, 58), (0.34, 101)] {
            let a = CASpringAnimation(perceptualDuration: time, bounce: 0.12)
            let w = sqrt(a.stiffness / a.mass), z = a.damping / (2 * sqrt(a.stiffness * a.mass)), d = w * sqrt(1 - z * z)
            for t in stride(from: 0.3, to: 0.6, by: 0.005) {
                XCTAssertLessThan(away * exp(-z * w * t) * (cos(d * t) + z * w / d * sin(d * t)), 0.75, "\(time) s, \(t) s in")
            }
        }
    }

    /// A result moves in; a correction that starts the task again does not blink.
    func testOnlyAResultMovesTheOpenBar() {
        for was: Store.Phase in [.thinking, .acting, .settling, .holding, .paused] {
            XCTAssertTrue(AppDelegate.showsItsEnd(from: was, to: .done, again: false))
            XCTAssertFalse(AppDelegate.showsItsEnd(from: was, to: .done, again: true))
            XCTAssertFalse(AppDelegate.showsItsEnd(from: was, to: .thinking, again: false))
        }
        XCTAssertFalse(AppDelegate.showsItsEnd(from: .idle, to: .done, again: false))
        XCTAssertFalse(AppDelegate.showsItsEnd(from: .done, to: .idle, again: false))
    }

    /// The content changes a moment before the window does.
    func testTheHangingBarStaysAtTheEdgeInAWindowOfAnotherSize() {
        for height: CGFloat in [30, 100, 300] {
            let store = Store()
            store.notch = notch
            store.resting = true
            var got: [CGRect] = []
            let p = Windows.commandBar(CommandBarView(store: store, submit: { _ in }, stop: {}, pauseOrResume: {}, answer: { _ in }, drawn: { got = $0 }))
            p.setFrame(NSRect(x: -9000, y: -9000, width: 508, height: height), display: true)
            p.orderFrontRegardless()
            defer { p.orderOut(nil) }
            RunLoop.main.run(until: Date().addingTimeInterval(0.4))
            let body = got.reduce(CGRect.null) { $0.union($1) }
            XCTAssertEqual(body.minY, 0, accuracy: 0.5, "window \(height) high")
            XCTAssertEqual(body.midX, 254, accuracy: 1)
            XCTAssertEqual(body.height, 32, accuracy: 0.5)
        }
    }

    /// The core must know the whole black body, or it clicks through it.
    func testTheHangingBarIsReportedUpToTheEdge() {
        for (set, width, height) in [
            ({ (s: Store) in s.resting = true }, 185 + 2 * NotchPlace.restSide, CGFloat(32)),
            ({ (s: Store) in s.beginTask("x"); s.compact = true }, 185 + 2 * NotchPlace.pillSide, CGFloat(32)),
            ({ (s: Store) in s.resting = true; s.beside = 10 }, 185, 32 + NotchPlace.lip),
            ({ (s: Store) in s.beginTask("x"); s.compact = true; s.beside = 10 }, 185, 32 + NotchPlace.lip),
            ({ (s: Store) in s.beginTask("x"); s.phase = .holding; s.holdKind = "confirm"; s.hold = "Send?" }, 388, CGFloat(0)),
        ] {
            let store = Store()
            store.notch = notch
            set(store)
            var got: [CGRect] = []
            let p = Windows.commandBar(CommandBarView(store: store, submit: { _ in }, stop: {}, pauseOrResume: {}, answer: { _ in }, drawn: { got = $0 }))
            let size = (p.contentViewController as? BarHostingController)?.sizeThatFits(in: NSSize(width: 508, height: 2000)) ?? .zero
            p.setFrame(NSRect(origin: NSPoint(x: -9000, y: -9000), size: size), display: true)
            p.orderFrontRegardless()
            defer { p.orderOut(nil) }
            RunLoop.main.run(until: Date().addingTimeInterval(0.4))
            let body = got.reduce(CGRect.null) { $0.union($1) }
            XCTAssertEqual(body.minY, 0, accuracy: 0.5, "no gap at the edge")
            XCTAssertEqual(body.width, width, accuracy: 1)
            XCTAssertEqual(body.midX, size.width / 2, accuracy: 1)
            if height > 0 { XCTAssertEqual(body.height, height, accuracy: 0.5) } else { XCTAssertGreaterThan(body.height, 60); XCTAssertLessThan(body.height, 90, "small: it lies over the app") }
        }
    }
}
