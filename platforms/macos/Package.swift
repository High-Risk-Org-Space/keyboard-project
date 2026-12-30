// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "KbImeMacOS",
    platforms: [
        .macOS(.v13)
    ],
    products: [
        .executable(name: "KBIME", targets: ["KbImeApp"])
    ],
    targets: [
        .target(
            name: "CKbFfi",
            path: "Sources/CKbFfi",
            publicHeadersPath: "include",
            cSettings: [
                .headerSearchPath("../../../../crates/kb-ffi/include")
            ]
        ),
        .executableTarget(
            name: "KbImeApp",
            dependencies: ["CKbFfi"],
            path: "Sources/KbImeApp",
            exclude: ["KbIme-Bridging-Header.h"],
            linkerSettings: [
                .linkedFramework("AppKit"),
                .linkedFramework("InputMethodKit"),
                .linkedFramework("Carbon"),
                .linkedLibrary("kb_ffi"),
                .unsafeFlags([
                    "-L", "../../target/aarch64-apple-darwin/release",
                    "-L", "../../target/release"
                ])
            ]
        ),
        .testTarget(
            name: "KbImeTests",
            dependencies: ["KbImeApp", "CKbFfi"],
            path: "Tests/KbImeTests"
        )
    ]
)
