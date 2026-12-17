#import <Foundation/Foundation.h>

/// Runs a block and turns an Objective-C exception into a return value.
/// AVAudioEngine raises NSExceptions (a tap in the wrong format, a player
/// started on a stopped engine) that Swift cannot catch; uncaught, they end
/// the app. Returns nil when the block finished, else the exception's reason.
NSString * _Nullable OXTry(void (NS_NOESCAPE ^ _Nonnull block)(void));
