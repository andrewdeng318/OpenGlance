#import <AppKit/AppKit.h>
#import <EventKit/EventKit.h>

// Called on a blocking worker. No observer, periodic fetch or calendar writes.
static BOOL canRead(EKEventStore *store, BOOL request) {
    EKAuthorizationStatus status = [EKEventStore authorizationStatusForEntityType:EKEntityTypeEvent];
    if (@available(macOS 14.0, *)) {
        if (status == EKAuthorizationStatusFullAccess) return YES;
    } else if (status == EKAuthorizationStatusAuthorized) {
        return YES;
    }
    if (!request || status == EKAuthorizationStatusDenied || status == EKAuthorizationStatusRestricted) return NO;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    __block BOOL allowed = NO;
    EKEventStoreRequestAccessCompletionHandler completion = ^(BOOL granted, NSError *error) {
        allowed = granted && !error;
        dispatch_semaphore_signal(done);
    };
    if (@available(macOS 14.0, *)) {
        [store requestFullAccessToEventsWithCompletion:completion];
    } else {
        [store requestAccessToEntityType:EKEntityTypeEvent completion:completion];
    }
    return dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 60 * NSEC_PER_SEC)) == 0 && allowed;
}

static NSString *safeParticipantName(EKParticipant *participant) {
    if (!participant || participant.participantType == EKParticipantTypeRoom ||
        participant.participantType == EKParticipantTypeResource) {
        return nil;
    }
    NSString *raw = participant.name;
    if (!raw.length || raw.length > 256) return nil;
    NSString *trimmed = [raw stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]];
    if (!trimmed.length || [trimmed containsString:@"@"] || [trimmed containsString:@"://"]) return nil;
    NSString *lower = trimmed.lowercaseString;
    if ([lower hasPrefix:@"mailto:"] || [lower hasPrefix:@"http:"] || [lower hasPrefix:@"https:"]) return nil;
    return trimmed;
}

static void collectAttendees(EKEvent *event, NSMutableArray *names, NSUInteger *totalCount) {
    NSMutableSet *seen = [NSMutableSet set];
    for (EKParticipant *participant in event.attendees) {
        if (participant.participantType == EKParticipantTypeRoom ||
            participant.participantType == EKParticipantTypeResource) {
            continue;
        }
        (*totalCount)++;
        NSString *name = safeParticipantName(participant);
        if (!name.length) continue;
        NSString *key = name.lowercaseString;
        if ([seen containsObject:key]) continue;
        [seen addObject:key];
        if (names.count < 12) [names addObject:name];
    }
    NSString *organizer = safeParticipantName(event.organizer);
    if (organizer.length) {
        NSString *key = organizer.lowercaseString;
        if (![seen containsObject:key]) {
            (*totalCount)++;
            [seen addObject:key];
            if (names.count < 12) [names addObject:organizer];
        }
    }
}

char *og_calendar_events(bool request) {
    @autoreleasepool {
        EKEventStore *store = [EKEventStore new];
        if (!canRead(store, request)) return NULL;
        NSDate *now = [NSDate date];
        NSDate *end = [now dateByAddingTimeInterval:7200];
        NSPredicate *range = [store predicateForEventsWithStartDate:now endDate:end calendars:nil];
        NSArray *events = [[store eventsMatchingPredicate:range]
            sortedArrayUsingSelector:@selector(compareStartDateWithEvent:)];
        NSMutableArray *out = [NSMutableArray array];
        NSDataDetector *detector = [NSDataDetector dataDetectorWithTypes:NSTextCheckingTypeLink error:nil];
        for (EKEvent *event in events) {
            if (event.allDay || event.status == EKEventStatusCanceled || !event.startDate || !event.endDate) continue;
            if ([event.endDate compare:now] != NSOrderedDescending || [event.startDate compare:end] != NSOrderedAscending) continue;
            NSMutableArray *links = [NSMutableArray array];
            if (event.URL.absoluteString.length && event.URL.absoluteString.length <= 4096)
                [links addObject:event.URL.absoluteString];
            for (NSString *field in @[event.location ?: @"", event.notes ?: @""]) {
                if (!field.length || field.length > 32768) continue;
                for (NSTextCheckingResult *item in [detector matchesInString:field options:0 range:NSMakeRange(0, field.length)]) {
                    if (links.count >= 12) break;
                    if (item.URL.absoluteString.length && item.URL.absoluteString.length <= 4096)
                        [links addObject:item.URL.absoluteString];
                }
            }
            NSMutableArray *attendees = [NSMutableArray array];
            NSUInteger attendeeCount = 0;
            collectAttendees(event, attendees, &attendeeCount);
            [out addObject:@{@"title":event.title.length <= 512 ? (event.title ?: @"") : @"",
                @"calendar":event.calendar.title ?: @"",
                @"start":@((long long)event.startDate.timeIntervalSince1970),
                @"end":@((long long)event.endDate.timeIntervalSince1970),
                @"links":links,
                @"attendees":attendees,
                @"attendeeCount":@(attendeeCount)}];
            if (out.count == 32) break;
        }
        NSData *json = [NSJSONSerialization dataWithJSONObject:out options:0 error:nil];
        NSString *value = [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding];
        return value ? strdup(value.UTF8String) : NULL;
    }
}

bool og_calendar_open(const char *value) {
    @autoreleasepool {
        NSURL *url = [NSURL URLWithString:[NSString stringWithUTF8String:value]];
        if (!url) return false;
        __block BOOL opened = NO;
        dispatch_sync(dispatch_get_main_queue(), ^{ opened = [NSWorkspace.sharedWorkspace openURL:url]; });
        return opened;
    }
}
