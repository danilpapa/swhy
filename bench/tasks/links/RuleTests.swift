import XCTest
@testable import Inbox

final class RuleTests: XCTestCase {
    func testNormal() {
        XCTAssertEqual(share("app://room"), "app://room")
    }
}
