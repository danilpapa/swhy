public func pin(_ id: Int, to list: [Int]) -> [Int] {
    return Array(([id] + list).prefix(3))
}
