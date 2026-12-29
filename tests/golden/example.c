#include <inttypes.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

int32_t ap_add(int32_t apv_a_1, int32_t apv_b_2);
int main(void);

int32_t ap_add(int32_t apv_a_1, int32_t apv_b_2) {
    (void)apv_a_1;
    (void)apv_b_2;
    return ((apv_a_1 + apv_b_2) + 2);
}

int main(void) {
    int32_t apt_0 = 1;
    int32_t apt_1 = 2;
    int32_t apt_2 = ap_add(apt_0, apt_1);
    int32_t apv_result_3 = apt_2;
    (void)apv_result_3;
    printf("%" PRId32 "\n", apv_result_3);
    puts((true) ? "true" : "false");
    return 0;
}

