"""How much does the video layer's temporal denoise smear moving things? (The user: with
`--video-temporal 80` or 90, a slow pan over the dark city blurred it, and the flying scarab
left a long trail.) Reads luma dumps of one video made with `--dump-video FILE OUT --processed`
(see VideoFields.py): a reference without the temporal filter, and the others with it.

For about 200 pictures spread over the video, the pixels where the reference moved are counted
(its 3x3 mean changed by at least 3 levels since the picture before: motion, a pan or a cut;
every 3rd pixel). For them it prints the mean |picture - reference|: what the temporal filter
held back from the new picture there (the smear), and the same for the 3x3 means (coarse
smear: the grain mostly cancels out in them, so removing grain from a moving area, which a
motion-compensated filter does on purpose, hardly counts there; blur and lag do). Split into
dark pixels (reference's 3x3 mean under 48) and all of them. Also the grain left there (mean
|pixel - its 3x3 mean| over the moving pixels): what motion compensation should bring down
(without it, a moving pixel keeps only its own picture's grain). The still pixels' gains (grain, flicker) are VideoFlicker.py's.

Usage: python3 -I Tools/Analysis/Scripts/VideoSmear.py REFERENCE DUMP [...]
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
import VideoFields  # noqa: E402


def lows(width, y, points):
    out = []
    for o in points:
        s = 0
        for k in (o - width, o, o + width):
            s += y[k - 1] + y[k] + y[k + 1]
        out.append(s / 9)
    return out


def main():
    args = sys.argv[1:]
    if len(args) < 2:
        sys.exit(__doc__)
    width, height, ref = VideoFields.read_dump(args[0])
    points = [r * width + c for r in range(1, height - 1, 3) for c in range(1, width - 1, 3)]
    step = max(1, (len(ref) - 1) // 200)
    moving = []  # (picture, index in points, dark)
    ref_lows = {}
    for k in range(1, len(ref), step):
        a, b = lows(width, ref[k - 1][1], points), lows(width, ref[k][1], points)
        ref_lows[k] = b
        for n, (la, lb) in enumerate(zip(a, b)):
            if abs(lb - la) >= 3:
                moving.append((k, n, lb < 48))
    for path in args[1:]:
        w, h, pictures = VideoFields.read_dump(path)
        if (w, h, len(pictures)) != (width, height, len(ref)):
            sys.exit(f"{path}: not the same video as {args[0]}")
        total = dark = coarse = coarse_dark = grain = 0.0
        nd = 0
        my_lows = {k: lows(width, pictures[k][1], points) for k in ref_lows}
        for k, n, is_dark in moving:
            o = points[n]
            d = abs(pictures[k][1][o] - ref[k][1][o])
            dc = abs(my_lows[k][n] - ref_lows[k][n])
            total += d
            coarse += dc
            grain += abs(pictures[k][1][o] - my_lows[k][n])
            if is_dark:
                dark += d
                coarse_dark += dc
                nd += 1
        name = "/".join(path.rsplit("/", 2)[-2:])
        m = max(len(moving), 1)
        print(f"RESULT {name}: moving pixels {len(moving)} (dark {nd}), smear {total / m:.2f}, dark {dark / max(nd, 1):.2f}; coarse smear {coarse / m:.2f}, dark {coarse_dark / max(nd, 1):.2f}; grain {grain / m:.2f}")


if __name__ == "__main__":
    main()
