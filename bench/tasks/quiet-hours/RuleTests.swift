import XCTest
@testable import Inbox

final class RuleTests: XCTestCase {
    func testNormal() {
        XCTAssertEqual(quiet(hour: 14, start: 9, end: 17), true)
    }
}
