import XCTest
@testable import Inbox

final class RuleTests: XCTestCase {
    func testNormal() {
        XCTAssertEqual(digest(["a:x","b:y"]), ["a:x","b:y"])
    }
}
