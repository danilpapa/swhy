#!/usr/bin/env bash
# fx-parse: Swift and Objective-C files with every example of the key table
# of docs/TZ.md («Формат ключа символа») and the tree-sitter pitfalls of
# «Подводные камни API». Used by the E2 tests (crates/swhy-core/tests/).
#
#   1  Swift: CardViewModel, its extension in another file, two global
#      functions with one key in two modules; ObjC: CardsController
#      (@interface in .h, @implementation in .m, a category in another .m)
#   2  the extension file moves to another module, its text unchanged
. "$(dirname "$0")/lib.sh"

fx_init "$1"

fx_write Cards/CardViewModel.swift <<'EOF'
import Foundation

@MainActor
final class CardViewModel {
    var isEmpty: Bool { items.isEmpty }
    private(set) var items: [Card] = []

    init(api: API) {
        self.api = api
    }

    func reloadCards() {
        guard !isLoading else { return }
        items.removeAll()
        load(id: "all") { [weak self] result in
            self?.apply(result)
        }
    }

    func load(id: String, completion: @escaping (Result<[Card], Error>) -> Void) {
        api.fetch(id: id, completion: completion)
    }

    func load(_ id: String) {
        load(id: id) { _ in }
    }

    subscript(index: Int) -> Card {
        items[index]
    }

    func make(from source: Source) -> Result<Card, Error> {
        .failure(CardError.empty)
    }

    struct State {
        func reset() {}
    }

#if DEBUG
    func dump() { print(items) }
#else
    func dump() {}
#endif
}
EOF
fx_write Cards/CardViewModel+Network.swift <<'EOF'
extension CardViewModel {
    func refresh() {
        reloadCards()
    }
}
EOF
fx_write Cards/Format.swift <<'EOF'
func formatAmount(_ amount: Int) -> String {
    return "\(amount) ₽"
}
EOF
fx_write Payments/Format.swift <<'EOF'
func formatAmount(_ amount: Int) -> String {
    return "$\(amount)"
}
EOF
fx_write Legacy/CardsController.h <<'EOF'
#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

typedef NS_ENUM(NSInteger, CardsState) {
    CardsStateIdle,
    CardsStateLoading,
};

@interface CardsController : NSObject
@property (nonatomic, readonly) NSArray<NSString *> *cards;
- (instancetype)initWithName:(NSString *)name NS_DESIGNATED_INITIALIZER;
- (void)loadCardsWithId:(NSString *)id completion:(void (^)(NSArray *cards))completion;
+ (instancetype)sharedInstance;
- (void)reset __attribute__((deprecated("use reload")));
@end

NS_ASSUME_NONNULL_END
EOF
fx_write Legacy/CardsController.m <<'EOF'
#import "CardsController.h"

@implementation CardsController

- (void)loadCardsWithId:(NSString *)id completion:(void (^)(NSArray *cards))completion {
    if (id == nil) {
        return;
    }
    [self.api fetch:id done:^(NSArray *result) {
        completion(result);
    }];
}

+ (instancetype)sharedInstance {
    static CardsController *shared;
    return shared;
}

@end
EOF
fx_write Legacy/CardsController+Network.m <<'EOF'
#import "CardsController.h"

@implementation CardsController (Network)

- (void)reloadFromNetwork {
    [self loadCardsWithId:@"all" completion:^(NSArray *cards) {}];
}

@end
EOF
fx_commit "Add cards" "2024-02-01T10:00:00+00:00"

fx_mv Cards/CardViewModel+Network.swift Network/CardViewModel+Network.swift
fx_commit "Move the network extension to the Network module" "2024-02-02T10:00:00+00:00"
