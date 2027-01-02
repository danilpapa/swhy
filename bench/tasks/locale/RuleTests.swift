import XCTest
@testable import Inbox

final class RuleTests: XCTestCase {
    func testNormal() {
        XCTAssertEqual(language("fr"), "fr")
    }
}
