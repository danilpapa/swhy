import XCTest
@testable import Inbox

final class RuleTests: XCTestCase {
    func testNormal() {
        XCTAssertEqual(visible(archived: false, pinned: false, muted: false), true)
    }
}
