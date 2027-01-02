import XCTest
@testable import Inbox

final class RuleTests: XCTestCase {
    func testNormal() {
        XCTAssertEqual(download(size: 5, wifi: false, manual: false), true)
    }
}
