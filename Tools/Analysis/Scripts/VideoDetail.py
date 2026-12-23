"""How much of a video's detail does the video layer's denoise keep? Reads luma dumps
(`--dump-video FILE OUT --processed`, see VideoFields.py): REFERENCE with only the dither weave
removed (`--video-deblock 0 --video-lookahead 0 --video-nlmeans 0`), then the ones to judge.
For about 10 of the pictures FROM to TO it takes the detail (each pixel minus its 3x3 mean, fine,
or its 7x7 mean, medium) and prints how much of the reference's is still there (the
regression slope: 1 = all of it).

Usage: python3 -I Tools/Analysis/Scripts/VideoDetail.py FROM TO REFERENCE DUMP [...]
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
import VideoFields  # noqa: E402


def detail(width, height, y, reach):
    out = []
    for r in range(4, height - 4, 3):
        for c in range(4, width - 4, 5):
            i = r * width + c
            total = sum(sum(y[i + d * width - reach:i + d * width + reach + 1]) for d in range(-reach, reach + 1))
            out.append(y[i] - total / (2 * reach + 1) ** 2)
    return out


def main():
    if len(sys.argv) < 5:
        sys.exit(__doc__)
    first, last = int(sys.argv[1]), int(sys.argv[2])
    chosen = range(first, last, max(1, (last - first) // 10))
    width, height, pictures = VideoFields.read_dump(sys.argv[3])
    reference = {(n, reach): detail(width, height, pictures[n][1], reach) for n in chosen for reach in (1, 3)}
    for path in sys.argv[4:]:
        _, _, pictures = VideoFields.read_dump(path)
        kept = []
        for reach in (1, 3):
            both = own = 0.0
            for n in chosen:
                for a, b in zip(reference[n, reach], detail(width, height, pictures[n][1], reach)):
                    both += a * b
                    own += a * a
            kept.append(both / own)
        print(f"RESULT {path.rsplit('/', 1)[-1]}: pictures {first}-{last}, fine detail kept {kept[0]:.2f}, medium {kept[1]:.2f}")


if __name__ == "__main__":
    main()
