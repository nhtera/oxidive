// swift-tools-version:6.0
import PackageDescription

let package = Package(
    name: "Oxidive",
    platforms: [.macOS(.v14)],
    targets: [
        .executableTarget(
            name: "Oxidive",
            path: "Sources/Oxidive",
            swiftSettings: [.swiftLanguageMode(.v5)]
        )
    ]
)
