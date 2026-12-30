// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "AIUsageHUD",
    platforms: [.macOS(.v14)],
    products: [
        .executable(name: "AIUsageHUD", targets: ["AIUsageHUD"]),
    ],
    targets: [
        .systemLibrary(name: "CAiusageFFI", path: "Sources/CAiusageFFI"),
        .target(name: "AIUsageHUDCore"),
        .executableTarget(
            name: "AIUsageHUD",
            dependencies: ["AIUsageHUDCore", "CAiusageFFI"],
            linkerSettings: [
                .linkedFramework("AppKit"),
                .linkedFramework("Carbon"),
                .linkedFramework("Combine"),
                .linkedFramework("SwiftUI"),
                .linkedFramework("UserNotifications"),
                .unsafeFlags(["-Xlinker", "-undefined", "-Xlinker", "dynamic_lookup"], .when(configuration: .debug)),
            ]
        ),
        .testTarget(name: "AIUsageHUDCoreTests", dependencies: ["AIUsageHUDCore"]),
    ],
    swiftLanguageModes: [.v5]
)
