import SwiftUI

/// Dark, quiet surfaces; teal means "Oxidive is acting", amber "waiting on you".
enum Theme {
    static let teal = Color(red: 0.18, green: 0.80, blue: 0.74)
    static let amber = Color(red: 1.0, green: 0.72, blue: 0.24)
    static let surface = Color(white: 0.10).opacity(0.94)
    static let chip = Color(white: 0.06).opacity(0.92)
    static let dim = Color(white: 0.55)

    static func color(_ p: Store.Phase) -> Color {
        switch p {
        case .holding: return amber
        case .thinking, .acting, .settling: return teal
        case .paused: return Color(white: 0.6)
        case .done: return teal
        case .idle: return dim
        case .listening: return teal
        }
    }
}
