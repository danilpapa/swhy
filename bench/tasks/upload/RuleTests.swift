import XCTest
@testable import Inbox

final class RuleTests: XCTestCase {
    func testNormal() {
        XCTAssertEqual(send(bytes: 32, offset: 4), true)
    }
}
