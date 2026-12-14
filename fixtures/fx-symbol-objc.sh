#!/usr/bin/env bash
. "$(dirname "$0")/lib.sh"
fx_init "$1"
fx_write A.m <<'OBJC'
@implementation Cards
- (void)load:(NSString *)key { use(key); }
@end
OBJC
fx_commit 'Introduce ObjC method' '2024-01-01T10:00:00+00:00'
fx_write A.m <<'OBJC'
@implementation Cards
- (void)fetch:(NSString *)key { use(key); }
@end
OBJC
fx_commit 'Rename selector' '2024-01-02T10:00:00+00:00'
fx_mv A.m B.m
fx_write B.m <<'OBJC'
@implementation Cards (Network)
- (void)fetch:(NSString *)key { use(key); }
@end
OBJC
fx_commit 'Move method into category in another file' '2024-01-03T10:00:00+00:00'
