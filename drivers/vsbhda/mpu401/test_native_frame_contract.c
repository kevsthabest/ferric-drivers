/* SPDX-License-Identifier: GPL-2.0-only */
#include <assert.h>
#include "native_frame_contract.h"

int main(void)
{
    struct ferric_frame_contract c = {0};
    c.epoch = 8;
    /* Stopped, fabricated cursor, and possible lap do not reserve. */
    assert(!ferric_frame_reserve(&c,8,1,false,true,true,240,240));
    assert(!ferric_frame_reserve(&c,8,1,true,false,true,240,240));
    assert(!ferric_frame_reserve(&c,8,1,true,true,false,240,240));
    assert(ferric_frame_reserve(&c,8,1,true,true,true,240,240)==240);
    assert(!ferric_frame_commit(&c,8,1,true,0));
    assert(c.verified_frames==0 && !c.hold);
    assert(!ferric_frame_reserve(&c,8,1,true,true,true,240,240)); /* stale */
    assert(ferric_frame_reserve(&c,8,2,true,true,true,240,160)==160);
    assert(!ferric_frame_commit(&c,8,1,true,160)); /* wrong ticket */
    assert(c.reserved==160 && c.verified_frames==0);
    assert(ferric_frame_commit(&c,8,2,true,160));
    assert(c.verified_frames==160 && !c.hold);
    assert(!ferric_frame_commit(&c,8,2,true,160)); /* duplicate */
    assert(ferric_frame_reserve(&c,8,3,true,true,true,240,240)==240);
    assert(!ferric_frame_commit(&c,8,3,true,239));
    assert(c.verified_frames==160 && c.hold && !c.reserved);
    assert(!ferric_frame_reserve(&c,8,4,true,true,true,240,240));

    c = (struct ferric_frame_contract){0};
    c.epoch = 10;
    assert(ferric_frame_reserve(&c,10,1,true,true,true,240,240)==240);
    assert(!ferric_frame_commit(&c,11,1,false,240)); /* stop/epoch change */
    assert(c.verified_frames==0 && c.hold);

    c = (struct ferric_frame_contract){0};
    c.verified_frames = UINT32_MAX-1;
    assert(ferric_frame_reserve(&c,0,1,true,true,true,2,2)==2);
    assert(!ferric_frame_commit(&c,0,1,true,2));
    assert(c.verified_frames==UINT32_MAX-1 && c.hold);
    return 0;
}
