public func retry(_ status: Int) -> Bool {
    return status >= 400
}
