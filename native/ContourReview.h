#pragma once

#import <Cocoa/Cocoa.h>

#include "CaseData.h"

@interface LFContourReview : NSObject
- (instancetype)initWithScan:(const CaseData&)scan example:(BOOL)example;
- (instancetype)initWithScan:(const CaseData&)scan example:(BOOL)example directory:(NSURL*)directory;
- (LFContourReview*)reviewForSelectedTarget:(const CaseData&)scan;
@property(nonatomic, readonly) BOOL matchesAppointment;
@property(nonatomic, readonly) BOOL canPresent;
@property(nonatomic, readonly) BOOL rejected;
@property(nonatomic, readonly) NSString* sourceSummary;
@property(nonatomic, readonly) NSString* status;
@property(nonatomic, readonly) NSString* findingLabel;
@property(nonatomic, readonly) BOOL requiresLumbarNumbering;
@property(nonatomic, readonly) NSString* numberingLevel;

- (BOOL)refresh;
- (void)clearAppointment;
- (BOOL)matchCaseID:(NSString*)caseID date:(NSString*)date sourceID:(NSString*)sourceID;
- (void)inspectPlane:(Plane)plane;
- (BOOL)recordApproval:(BOOL)approved reviewer:(NSString*)reviewer location:(NSString*)location;
- (BOOL)recordNumbering:(NSString*)level reader:(NSString*)reader sagittalIndex:(NSInteger)index;
- (void)promptForAppointmentInWindow:(NSWindow*)window completion:(void (^)(BOOL))completion;
- (void)promptForDecisionInWindow:(NSWindow*)window completion:(void (^)(BOOL))completion;
- (void)promptForNumberingInWindow:(NSWindow*)window scan:(const CaseData&)scan completion:(void (^)(void))completion;
@end

void populateTargetPicker(NSPopUpButton* picker, const CaseData& scan);
NSImage* caseMRIImage(LfScanImage data);
int checkCaseReviews(const std::filesystem::path& assets, const std::filesystem::path& targetCase);
int checkDatedCaseReviews(const std::filesystem::path& baseline, const std::filesystem::path& later,
                          const std::filesystem::path& wrongContour);
int checkLumbarReviews(const std::filesystem::path& ambiguous, const std::filesystem::path& numbered,
                       const std::filesystem::path& changed);
