#!/usr/bin/env bash
# A positive input executes the guard but gives the same answer without it.
. "$(dirname "$0")/lib.sh"
fx_init "$1"

fx_write .gitignore <<'EOF'
.build/
.swiftpm/
EOF
fx_write Package.swift <<'EOF'
// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "Cards",
    platforms: [.macOS(.v13)],
    products: [.library(name: "Cards", targets: ["Cards"])],
    targets: [
        .target(name: "Cards"),
        .testTarget(name: "CardsTests", dependencies: ["Cards"])
    ]
)
EOF
fx_write Sources/Cards/Cards.swift <<'EOF'
public func reload(_ count: Int) -> Int {
    return count
}
EOF
fx_write Tests/CardsTests/ReloadTests.swift <<'EOF'
import Cards
import Testing

@Suite
struct ReloadTests {
    @Test func positive() {
        #expect(reload(4) == 4)
    }
}
EOF
fx_commit "Add card count and positive test" "2024-01-10T10:00:00+00:00"

fx_write Sources/Cards/Cards.swift <<'EOF'
public func reload(_ count: Int) -> Int {
    guard count >= 0 else { return 0 }
    return count
}
EOF
fx_write Tests/CardsTests/CardTests.swift <<'EOF'
import Cards
import XCTest

final class CardTests: XCTestCase {
    func testNegative() {
        XCTAssertEqual(reload(-1), 0)
    }
}
EOF
fx_commit "fix: prevent negative card counts (IOS-120)" "2024-01-11T10:00:00+00:00"
