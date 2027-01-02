import XCTest
@testable import Inbox

final class RuleTests: XCTestCase {
    func testNormal() {
        XCTAssertEqual(retry(503), true)
    }
}
