#import "ContourReview.h"
#import <CommonCrypto/CommonDigest.h>

#include <array>

namespace {
NSURL* reviewDirectory() {
    NSURL* support = [NSFileManager.defaultManager URLsForDirectory:NSApplicationSupportDirectory
                                                           inDomains:NSUserDomainMask].firstObject;
    NSString* application = NSBundle.mainBundle.bundleIdentifier ?: @"org.lupaframe.consult";
    return [[support URLByAppendingPathComponent:application isDirectory:YES]
                     URLByAppendingPathComponent:@"Contour Reviews" isDirectory:YES];
}

NSURL* reviewFile(NSURL* directory, NSString* fingerprint) {
    return [[directory URLByAppendingPathComponent:fingerprint] URLByAppendingPathExtension:@"json"];
}

NSString* reviewText(LfText value) {
    return [[NSString alloc] initWithBytes:value.data length:value.len encoding:NSUTF8StringEncoding] ?: @"";
}
}

NSString* contourReviewFingerprint(const CaseData& scan) {
    // Bind the decision to the loaded data, which stays consistent if the file changes on disk.
    const char version[] = "LupaFrame contour review 1";
    auto* components = [NSMutableData dataWithBytes:version length:sizeof(version)];
    auto add = [components](const void* bytes, size_t size) {
        std::array<unsigned char, CC_SHA256_DIGEST_LENGTH> digest;
        CC_SHA256(bytes, static_cast<CC_LONG>(size), digest.data());
        [components appendBytes:digest.data() length:digest.size()];
    };
    const auto& volume = scan.volume();
    const auto count = size_t(volume.dimensions[0]) * volume.dimensions[1] * volume.dimensions[2];
    add(volume.dimensions, sizeof(volume.dimensions));
    add(volume.spacing_mm, sizeof(volume.spacing_mm));
    add(volume.ras_origin_mm, sizeof(volume.ras_origin_mm));
    add(volume.finding_voxel, sizeof(volume.finding_voxel));
    add(&volume.finding_volume_ml, sizeof(volume.finding_volume_ml));
    add(volume.signal, count);
    add(volume.brain, count);
    add(volume.finding, count);
    for (bool finding : {false, true}) {
        const auto mesh = scan.mesh(finding);
        add(mesh.positions, mesh.vertex_count * sizeof(*mesh.positions));
        add(mesh.indices, mesh.index_count * sizeof(*mesh.indices));
    }
    const auto notes = scan.notes();
    for (const auto field : {notes.overview, notes.collection, notes.licence, notes.sourceUrl,
                             notes.sequence, notes.segmentation, notes.preparation}) {
        add(field.data, field.len);
    }
    std::array<unsigned char, CC_SHA256_DIGEST_LENGTH> digest;
    CC_SHA256(components.bytes, static_cast<CC_LONG>(components.length), digest.data());
    constexpr auto alphabet = "0123456789abcdef";
    char hex[2 * CC_SHA256_DIGEST_LENGTH + 1]{};
    for (size_t i = 0; i < digest.size(); ++i) {
        hex[2 * i] = alphabet[digest[i] >> 4];
        hex[2 * i + 1] = alphabet[digest[i] & 15];
    }
    return [NSString stringWithUTF8String:hex];
}

NSDictionary* loadContourReview(NSString* fingerprint) {
    if (!fingerprint.length) return nil;
    NSURL* file = reviewFile(reviewDirectory(), fingerprint);
    if (!file) return nil;
    NSData* data = [NSData dataWithContentsOfURL:file];
    if (!data) return nil;
    id record = [NSJSONSerialization JSONObjectWithData:data options:0 error:nullptr];
    if (![record isKindOfClass:NSDictionary.class]) return nil;
    if (![fingerprint isEqual:record[@"case_sha256"]]) return nil;
    if (![record[@"decision"] isEqual:@"approved"] && ![record[@"decision"] isEqual:@"rejected"]) return nil;
    if (![record[@"reviewer"] isKindOfClass:NSString.class] || ![record[@"reviewer"] length]) return nil;
    if (![record[@"reviewed_at"] isKindOfClass:NSString.class] || ![record[@"reviewed_at"] length]) return nil;
    return record;
}

NSDictionary* saveContourReview(NSString* fingerprint, bool approved, NSString* reviewer, LfCaseNotes notes,
                                NSError** error) {
    NSURL* directory = reviewDirectory();
    if (!directory || ![NSFileManager.defaultManager createDirectoryAtURL:directory
        withIntermediateDirectories:YES attributes:@{NSFilePosixPermissions: @0700} error:error]) return nil;
    auto* record = @{
        @"case_sha256": fingerprint,
        @"decision": approved ? @"approved" : @"rejected",
        @"reviewer": reviewer,
        @"reviewed_at": [[NSISO8601DateFormatter new] stringFromDate:NSDate.date],
        @"source": @{
            @"collection": reviewText(notes.collection),
            @"sequence": reviewText(notes.sequence),
            @"segmentation": reviewText(notes.segmentation),
            @"preparation": reviewText(notes.preparation),
        },
    };
    NSData* data = [NSJSONSerialization dataWithJSONObject:record
        options:NSJSONWritingPrettyPrinted | NSJSONWritingSortedKeys error:error];
    if (!data || ![data writeToURL:reviewFile(directory, fingerprint) options:NSDataWritingAtomic error:error]) return nil;
    return record;
}
