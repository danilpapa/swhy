#!/usr/bin/env bash
# fx-history: line-range history v0 (E3 in docs/TZ.md) compared with
# `git log -L`. The main file starts as Cards/CardList.swift and ends as
# Feature/CardListModel.swift.
#
#    1  add Cards/CardList.swift, Legacy/Notes.swift, Legacy/Old.swift
#    2  insert a header above the class (lines only move)
#    3  edit the guard of reload()
#    4  rename Cards/CardList.swift -> Cards/CardListModel.swift (content unchanged)
#    5  rename to Feature/CardListModel.swift and edit reload()
#    6  (branch feature) edit filter(by:)
#    7  (main) edit count
#    8  merge feature into main (clean merge)
#    9  (branch evil) edit notify()
#   10  (main) change the type of api
#   11  merge evil into main, changing reload() in the merge commit itself
#   12  delete two lines inside reload()
#   13  add a method at the end of the class
#   14  (branch badge) add Cards/Badge.swift
#   15  (badge) edit Badge.swift
#   16  merge badge into main (the file is new relative to the first parent)
#   17  add Cards/Fresh.swift and delete Legacy/Notes.swift (unrelated)
#   18  rename Legacy/Old.swift -> Cards/Rewritten.swift, mostly rewritten
. "$(dirname "$0")/lib.sh"

fx_init "$1"

fx_write Cards/CardList.swift <<'EOF'
import Foundation

final class CardList {
    private var cards: [Card] = []
    private let api: API

    init(api: API) {
        self.api = api
    }

    func reload() {
        guard api.isReachable else { return }
        let fresh = api.fetchCards()
        cards = fresh
        notify()
    }

    func filter(by query: String) -> [Card] {
        let q = query.lowercased()
        return cards.filter { $0.title.lowercased().contains(q) }
    }

    var count: Int {
        cards.count
    }

    private func notify() {
        NotificationCenter.default.post(name: .cardsChanged, object: self)
    }
}
EOF
fx_write Legacy/Notes.swift <<'EOF'
// Release notes are kept in the wiki now.
enum Notes {
    static let version = "1.0"
}
EOF
fx_write Legacy/Old.swift <<'EOF'
final class OldStore {
    var items: [String] = []

    func add(_ item: String) {
        items.append(item)
    }

    func removeAll() {
        items.removeAll()
    }
}
EOF
fx_commit "Add CardList" "2024-01-10T10:00:00+00:00"

fx_write Cards/CardList.swift <<'EOF'
//
// CardList.swift
//
import Foundation

final class CardList {
    private var cards: [Card] = []
    private let api: API

    init(api: API) {
        self.api = api
    }

    func reload() {
        guard api.isReachable else { return }
        let fresh = api.fetchCards()
        cards = fresh
        notify()
    }

    func filter(by query: String) -> [Card] {
        let q = query.lowercased()
        return cards.filter { $0.title.lowercased().contains(q) }
    }

    var count: Int {
        cards.count
    }

    private func notify() {
        NotificationCenter.default.post(name: .cardsChanged, object: self)
    }
}
EOF
fx_commit "Insert header above" "2024-01-11T10:00:00+00:00"

fx_write Cards/CardList.swift <<'EOF'
//
// CardList.swift
//
import Foundation

final class CardList {
    private var cards: [Card] = []
    private let api: API

    init(api: API) {
        self.api = api
    }

    func reload() {
        guard api.isReachable, !api.isBusy else { return }
        let fresh = api.fetchCards()
        cards = fresh
        notify()
    }

    func filter(by query: String) -> [Card] {
        let q = query.lowercased()
        return cards.filter { $0.title.lowercased().contains(q) }
    }

    var count: Int {
        cards.count
    }

    private func notify() {
        NotificationCenter.default.post(name: .cardsChanged, object: self)
    }
}
EOF
fx_commit "Edit reload guard" "2024-01-12T10:00:00+00:00"

fx_mv Cards/CardList.swift Cards/CardListModel.swift
fx_commit "Rename CardList.swift to CardListModel.swift" "2024-01-13T10:00:00+00:00"

fx_mv Cards/CardListModel.swift Feature/CardListModel.swift
fx_write Feature/CardListModel.swift <<'EOF'
//
// CardList.swift
//
import Foundation

final class CardList {
    private var cards: [Card] = []
    private let api: API

    init(api: API) {
        self.api = api
    }

    func reload() {
        guard api.isReachable, !api.isBusy else { return }
        let fresh = api.fetchCards()
        cards = fresh.sorted()
        notify()
    }

    func filter(by query: String) -> [Card] {
        let q = query.lowercased()
        return cards.filter { $0.title.lowercased().contains(q) }
    }

    var count: Int {
        cards.count
    }

    private func notify() {
        NotificationCenter.default.post(name: .cardsChanged, object: self)
    }
}
EOF
fx_commit "Move to Feature and sort cards" "2024-01-14T10:00:00+00:00"

fx_branch feature
fx_write Feature/CardListModel.swift <<'EOF'
//
// CardList.swift
//
import Foundation

final class CardList {
    private var cards: [Card] = []
    private let api: API

    init(api: API) {
        self.api = api
    }

    func reload() {
        guard api.isReachable, !api.isBusy else { return }
        let fresh = api.fetchCards()
        cards = fresh.sorted()
        notify()
    }

    func filter(by query: String) -> [Card] {
        let q = query.lowercased().trimmingCharacters(in: .whitespaces)
        return cards.filter { $0.title.lowercased().contains(q) }
    }

    var count: Int {
        cards.count
    }

    private func notify() {
        NotificationCenter.default.post(name: .cardsChanged, object: self)
    }
}
EOF
fx_commit "Trim the filter query" "2024-01-15T10:00:00+00:00"

fx_checkout main
fx_write Feature/CardListModel.swift <<'EOF'
//
// CardList.swift
//
import Foundation

final class CardList {
    private var cards: [Card] = []
    private let api: API

    init(api: API) {
        self.api = api
    }

    func reload() {
        guard api.isReachable, !api.isBusy else { return }
        let fresh = api.fetchCards()
        cards = fresh.sorted()
        notify()
    }

    func filter(by query: String) -> [Card] {
        let q = query.lowercased()
        return cards.filter { $0.title.lowercased().contains(q) }
    }

    var count: Int {
        cards.isEmpty ? 0 : cards.count
    }

    private func notify() {
        NotificationCenter.default.post(name: .cardsChanged, object: self)
    }
}
EOF
fx_commit "Count without crashing" "2024-01-16T10:00:00+00:00"

fx_merge feature "Merge feature" "2024-01-17T10:00:00+00:00"

fx_branch evil
fx_write Feature/CardListModel.swift <<'EOF'
//
// CardList.swift
//
import Foundation

final class CardList {
    private var cards: [Card] = []
    private let api: API

    init(api: API) {
        self.api = api
    }

    func reload() {
        guard api.isReachable, !api.isBusy else { return }
        let fresh = api.fetchCards()
        cards = fresh.sorted()
        notify()
    }

    func filter(by query: String) -> [Card] {
        let q = query.lowercased().trimmingCharacters(in: .whitespaces)
        return cards.filter { $0.title.lowercased().contains(q) }
    }

    var count: Int {
        cards.isEmpty ? 0 : cards.count
    }

    private func notify() {
        NotificationCenter.default.post(name: .cardsChanged, object: self, userInfo: nil)
    }
}
EOF
fx_commit "Pass userInfo in notify" "2024-01-18T10:00:00+00:00"

fx_checkout main
fx_write Feature/CardListModel.swift <<'EOF'
//
// CardList.swift
//
import Foundation

final class CardList {
    private var cards: [Card] = []
    private let api: CardsAPI

    init(api: CardsAPI) {
        self.api = api
    }

    func reload() {
        guard api.isReachable, !api.isBusy else { return }
        let fresh = api.fetchCards()
        cards = fresh.sorted()
        notify()
    }

    func filter(by query: String) -> [Card] {
        let q = query.lowercased().trimmingCharacters(in: .whitespaces)
        return cards.filter { $0.title.lowercased().contains(q) }
    }

    var count: Int {
        cards.isEmpty ? 0 : cards.count
    }

    private func notify() {
        NotificationCenter.default.post(name: .cardsChanged, object: self)
    }
}
EOF
fx_commit "Use CardsAPI" "2024-01-19T10:00:00+00:00"

fx_merge_start evil
fx_write Feature/CardListModel.swift <<'EOF'
//
// CardList.swift
//
import Foundation

final class CardList {
    private var cards: [Card] = []
    private let api: CardsAPI

    init(api: CardsAPI) {
        self.api = api
    }

    func reload() {
        guard api.isReachable, !api.isBusy else { return }
        let fresh = api.fetchCards()
        cards = fresh.sorted()
        notify()
        api.logReload()
    }

    func filter(by query: String) -> [Card] {
        let q = query.lowercased().trimmingCharacters(in: .whitespaces)
        return cards.filter { $0.title.lowercased().contains(q) }
    }

    var count: Int {
        cards.isEmpty ? 0 : cards.count
    }

    private func notify() {
        NotificationCenter.default.post(name: .cardsChanged, object: self, userInfo: nil)
    }
}
EOF
fx_commit "Merge evil and log reloads" "2024-01-20T10:00:00+00:00"

fx_write Feature/CardListModel.swift <<'EOF'
//
// CardList.swift
//
import Foundation

final class CardList {
    private var cards: [Card] = []
    private let api: CardsAPI

    init(api: CardsAPI) {
        self.api = api
    }

    func reload() {
        guard api.isReachable, !api.isBusy else { return }
        notify()
        api.logReload()
    }

    func filter(by query: String) -> [Card] {
        let q = query.lowercased().trimmingCharacters(in: .whitespaces)
        return cards.filter { $0.title.lowercased().contains(q) }
    }

    var count: Int {
        cards.isEmpty ? 0 : cards.count
    }

    private func notify() {
        NotificationCenter.default.post(name: .cardsChanged, object: self, userInfo: nil)
    }
}
EOF
fx_commit "Stop fetching in reload" "2024-01-21T10:00:00+00:00"

fx_write Feature/CardListModel.swift <<'EOF'
//
// CardList.swift
//
import Foundation

final class CardList {
    private var cards: [Card] = []
    private let api: CardsAPI

    init(api: CardsAPI) {
        self.api = api
    }

    func reload() {
        guard api.isReachable, !api.isBusy else { return }
        notify()
        api.logReload()
    }

    func filter(by query: String) -> [Card] {
        let q = query.lowercased().trimmingCharacters(in: .whitespaces)
        return cards.filter { $0.title.lowercased().contains(q) }
    }

    var count: Int {
        cards.isEmpty ? 0 : cards.count
    }

    private func notify() {
        NotificationCenter.default.post(name: .cardsChanged, object: self, userInfo: nil)
    }

    func clear() {
        cards.removeAll()
        notify()
    }
}
EOF
fx_commit "Add clear()" "2024-01-22T10:00:00+00:00"

fx_branch badge
fx_write Cards/Badge.swift <<'EOF'
struct Badge {
    let count: Int

    var text: String {
        count > 99 ? "99+" : String(count)
    }
}
EOF
fx_commit "Add Badge" "2024-01-23T10:00:00+00:00"

fx_write Cards/Badge.swift <<'EOF'
struct Badge {
    let count: Int

    var text: String {
        count > 999 ? "999+" : String(count)
    }

    var isHidden: Bool { count == 0 }
}
EOF
fx_commit "Badge shows up to 999" "2024-01-24T10:00:00+00:00"

fx_checkout main
fx_merge badge "Merge badge" "2024-01-25T10:00:00+00:00"

fx_write Cards/Fresh.swift <<'EOF'
struct Fresh {
    let createdAt: Date
    let ttl: TimeInterval

    var isStale: Bool {
        Date().timeIntervalSince(createdAt) > ttl
    }
}
EOF
fx_rm Legacy/Notes.swift
fx_commit "Add Fresh, drop the notes" "2024-01-26T10:00:00+00:00"

fx_rm Legacy/Old.swift
fx_write Cards/Rewritten.swift <<'EOF'
final class CardStore {
    private(set) var cards: [Card] = []
    private let queue = DispatchQueue(label: "cards")

    func replace(with newCards: [Card]) {
        queue.sync { cards = newCards }
    }

    func removeAll() {
        items.removeAll()
    }
}
EOF
fx_commit "Rewrite the old store as CardStore" "2024-01-27T10:00:00+00:00"
