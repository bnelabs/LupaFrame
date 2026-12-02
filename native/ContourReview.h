#pragma once

#import <Foundation/Foundation.h>

#include "CaseData.h"

NSString* contourReviewFingerprint(const CaseData& scan);
NSDictionary* loadContourReview(NSString* fingerprint);
NSDictionary* saveContourReview(NSString* fingerprint, bool approved, NSString* reviewer, LfCaseNotes notes,
                                NSError** error);
