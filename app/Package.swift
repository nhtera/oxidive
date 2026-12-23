// swift-tools-version:6.0
import PackageDescription

let package = Package(
    name: "Oxidive",
    platforms: [.macOS(.v14)],
    // The link to the iPhone app, shared with it.
    dependencies: [.package(path: "../link")],
    targets: [
        // Catches the Objective-C exceptions AVAudioEngine can raise.
        .target(name: "OxidiveObjC", path: "Sources/OxidiveObjC", publicHeadersPath: "include"),
        .executableTarget(
            name: "Oxidive",
            dependencies: ["OxidiveObjC", .product(name: "Gateway", package: "link"), .product(name: "Video", package: "link"), .product(name: "OxidiveLink", package: "link")],
            path: "Sources/Oxidive",
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .testTarget(name: "OxidiveTests", dependencies: ["Oxidive", .product(name: "FakeMac", package: "link"), .product(name: "ScriptedPhone", package: "link"), .product(name: "Gateway", package: "link"), .product(name: "OxidiveLink", package: "link")], path: "Tests/OxidiveTests", swiftSettings: [.swiftLanguageMode(.v5)])
    ]
)
