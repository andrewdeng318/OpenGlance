#import <Foundation/Foundation.h>
#include <stdlib.h>
#include <string.h>

char *og_traditional_to_simplified(const char *input) {
    if (!input) {
        return NULL;
    }
    @autoreleasepool {
        NSString *source = [NSString stringWithUTF8String:input];
        if (!source) {
            return strdup(input);
        }
        NSString *converted = [source stringByApplyingTransform:@"Traditional-Simplified" reverse:NO];
        const char *utf8 = converted ? [converted UTF8String] : NULL;
        return strdup(utf8 ? utf8 : input);
    }
}

void og_free_c_string(char *ptr) {
    free(ptr);
}
