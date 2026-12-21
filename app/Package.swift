// swift-tools-version:6.0
import PackageDescription

let package = Package(
    name: "Oxidive",
    platforms: [.macOS(.v14)],
    targets: [
        // Catches the Objective-C exceptions AVAudioEngine can raise.
        .target(name: "OxidiveObjC", path: "Sources/OxidiveObjC", publicHeadersPath: "include"),
        .executableTarget(
            name: "Oxidive",
            dependencies: ["OxidiveObjC"],
            path: "Sources/Oxidive",
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .testTarget(name: "OxidiveTests", dependencies: ["Oxidive"], path: "Tests/OxidiveTests", swiftSettings: [.swiftLanguageMode(.v5)])
    ]
)
