#!/usr/bin/env bash
. "$(dirname "$0")/lib.sh"
fx_init "$1"
for name in CardColor TileColor; do
fx_write "$name.m" <<OBJC
@implementation $name
- (instancetype)initWithName:(NSString *)name age:(int)age { return self; }
+ (instancetype)colorWithRed:(int)red { return nil; }
- (BOOL)saveAndReturnError:(NSError **)error { return YES; }
- (void)getCardsWithCompletion:(void (^)(void))completion { completion(); }
- (void)reload:(int)value { use(value); }
@end
OBJC
done
fx_write Legacy.m <<'OBJC'
@implementation Old
- (void)push { [self record:@"packId" count:42]; }
@end
OBJC
fx_commit 'Original methods' '2024-01-01T10:00:00+00:00'
fx_rm Legacy.m
fx_commit 'Remove obsolete implementation' '2024-01-02T10:00:00+00:00'
fx_rm CardColor.m
for name in CardColor TileColor; do
fx_write "$name.swift" <<SWIFT
class $name: NSObject {
    init(name: String, age: Int) {}
    init(red: Int) {}
    func save() throws {}
    func cards() async {}
    @objc(reload:) func refresh(_ value: Int) {}
}
SWIFT
done
fx_write UI/Panel.swift <<'SWIFT'
class Panel {
    func submit() { record("packId", count: 42) }
}
SWIFT
fx_commit 'Rewrite and coexist' '2024-01-03T10:00:00+00:00'
fx_rm TileColor.m
fx_commit 'Drop remaining ObjC' '2024-02-01T10:00:00+00:00'
for name in Machine Manual Live Late; do
fx_write "$name.m" <<OBJC
@implementation $name
- (void)reset {}
@end
OBJC
done
fx_write .gitattributes <<'ATTR'
Machine.m linguist-generated=true
ATTR
fx_commit 'More candidates' '2024-02-02T10:00:00+00:00'
for name in Machine Manual Live Late Future; do
fx_write "$name.swift" <<SWIFT
class $name {
    func reset() {}
}
SWIFT
done
fx_rm Machine.m
fx_rm Manual.m
fx_commit 'Introduce methods' '2024-02-03T10:00:00+00:00'
fx_write Future.m <<'OBJC'
@implementation Future
- (void)reset {}
@end
OBJC
fx_commit 'Not an ancestor of the Swift method' '2024-02-04T10:00:00+00:00'
fx_rm Future.m
fx_commit 'Remove future method' '2024-02-05T10:00:00+00:00'
fx_rm Late.m
fx_commit 'Remove after window' '2024-09-01T10:00:00+00:00'
