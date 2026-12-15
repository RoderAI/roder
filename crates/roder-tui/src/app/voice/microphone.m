#import <AVFoundation/AVFoundation.h>

@interface RoderMicrophone : NSObject
@property(strong) AVAudioRecorder *recorder;
@property BOOL closed;
@property int status;
@end
@implementation RoderMicrophone
@end

void *roder_mic_start(const char *path) {
    @autoreleasepool {
        RoderMicrophone *mic = [RoderMicrophone new];
        NSURL *url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
        [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL granted) {
            @synchronized (mic) {
                // The user can cancel or switch projects during the system prompt.
                if (mic.closed) return;
                if (!granted) {
                    mic.status = -1;
                    return;
                }
                NSDictionary *settings = @{
                    AVFormatIDKey: @(kAudioFormatLinearPCM),
                    AVSampleRateKey: @16000,
                    AVNumberOfChannelsKey: @1,
                    AVLinearPCMBitDepthKey: @16
                };
                mic.recorder = [[AVAudioRecorder alloc] initWithURL:url settings:settings error:nil];
                mic.recorder.meteringEnabled = YES;
                mic.status = [mic.recorder record] ? 1 : -2;
            }
        }];
        return (__bridge_retained void *)mic;
    }
}

int roder_mic_level(void *handle) {
    @autoreleasepool {
        RoderMicrophone *mic = (__bridge RoderMicrophone *)handle;
        @synchronized (mic) {
            if (mic.status != 1) return mic.status;
            if (!mic.recorder.recording) return -2;
            [mic.recorder updateMeters];
            return MAX(1, 60 + (int)[mic.recorder averagePowerForChannel:0]);
        }
    }
}

void roder_mic_stop(void *handle) {
    @autoreleasepool {
        RoderMicrophone *mic = (__bridge_transfer RoderMicrophone *)handle;
        @synchronized (mic) {
            mic.closed = YES;
            [mic.recorder stop];
        }
    }
}
