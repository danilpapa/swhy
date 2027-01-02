import XCTest
@testable import Inbox

final class RuleTests: XCTestCase {
    func testNormal() {
        XCTAssertEqual(reply(deleted: false, comment: ""), true)
    }
}
