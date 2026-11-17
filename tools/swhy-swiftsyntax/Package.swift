// swift-tools-version:6.0
// SwiftSyntax fallback of swhy (docs/TZ.md, «Риски и запасные варианты»).
import PackageDescription

let package = Package(
    name: "swhy-swiftsyntax",
    platforms: [.macOS(.v13)],
    dependencies: [
        .package(url: "https://github.com/swiftlang/swift-syntax.git", exact: "602.0.0"),
    ],
    targets: [
        .executableTarget(
            name: "swhy-swiftsyntax",
            dependencies: [
                .product(name: "SwiftSyntax", package: "swift-syntax"),
                .product(name: "SwiftParser", package: "swift-syntax"),
            ]
        ),
    ]
)
