// swift-tools-version: 6.0
import PackageDescription

// Everything the iOS app knows that isn't a view: the server's wire types, the client that
// speaks to it, the store views read, and the logic that shapes what they show. No dependencies,
// so `swift test` runs it on a Mac without a simulator.
let package = Package(
    name: "RtveliKit",
    platforms: [.iOS(.v18), .macOS(.v15)],
    products: [.library(name: "RtveliKit", targets: ["RtveliKit"])],
    targets: [
        .target(name: "RtveliKit"),
        .testTarget(name: "RtveliKitTests", dependencies: ["RtveliKit"], resources: [.copy("Fixtures")]),
    ],
    swiftLanguageModes: [.v6]
)
