// swift-tools-version:6.0
import PackageDescription

let v5: [SwiftSetting] = [.swiftLanguageMode(.v5)]

/// The Mac's side of the link to an iPhone.
let package = Package(
    name: "OxidiveLink",
    platforms: [.macOS(.v14)],
    products: [
        .library(name: "OxidiveLink", targets: ["OxidiveLink"]),
        .library(name: "Gateway", targets: ["Gateway"]),
        .library(name: "Video", targets: ["Video"]),
        // For tests only; the app does not link them.
        .library(name: "FakeMac", targets: ["FakeMac"]),
        .library(name: "ScriptedPhone", targets: ["ScriptedPhone"]),
    ],
    targets: [
        // Messages, framing, pairing and pinned TLS.
        .target(name: "OxidiveLink", swiftSettings: v5),
        // Lets phones in and passes on what they may ask for.
        .target(name: "Gateway", dependencies: ["OxidiveLink"], swiftSettings: v5),
        // The screen as H.264, for a setting that is off.
        .target(name: "Video", dependencies: ["OxidiveLink"], swiftSettings: v5),
        // A scripted task on a drawn screen. Never reads or controls the real one.
        .target(name: "FakeMac", dependencies: ["Gateway", "Video"], swiftSettings: v5),
        .target(name: "ScriptedPhone", dependencies: ["OxidiveLink"], path: "Tests/ScriptedPhone", swiftSettings: v5),
        .testTarget(name: "LinkTests", dependencies: ["OxidiveLink"], swiftSettings: v5),
        .testTarget(name: "GatewayTests", dependencies: ["FakeMac", "ScriptedPhone"], swiftSettings: v5),
    ]
)
