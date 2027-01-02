import XCTest
@testable import Inbox

final class RuleTests: XCTestCase {
    func testNormal() {
        XCTAssertEqual(preview(locked: false, own: false, enabled: true), "text")
    }
}
