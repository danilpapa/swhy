import XCTest
@testable import Inbox

final class RuleTests: XCTestCase {
    func testNormal() {
        XCTAssertEqual(keepDraft(text: "ok", files: 0), true)
    }
}
