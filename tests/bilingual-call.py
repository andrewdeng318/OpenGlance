"""Generate two isolated macOS call tracks without recording or playing audio."""
from pathlib import Path
import subprocess
import sys
import tempfile
import wave

RATE = 16_000
SLOT = 7
TURNS = (
    ("remote", "Samantha", "The blue train leaves at nine tomorrow morning."),
    ("near", "Tingting", "我们明天上午九点在车站见面。"),
    ("remote", "Tingting", "第一项任务是检查蓝色的箱子。"),
    ("near", "Samantha", "We have three boxes and two tickets."),
    ("remote", "Samantha", "Please check the map before you leave."),
    ("near", "Tingting", "请记得带上地图和两张车票。"),
    ("remote", "Tingting", "下午三点我们在公园门口集合。"),
    ("near", "Samantha", "The last stop is the park at three."),
)


def write(path, frames):
    with wave.open(str(path), "wb") as out:
        out.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
        out.writeframes(frames)


def generate(folder):
    folder.mkdir(mode=0o700)
    tracks = {side: bytearray(len(TURNS) * SLOT * RATE * 2) for side in ("remote", "near")}
    with tempfile.TemporaryDirectory() as tmp:
        for index, (side, voice, text) in enumerate(TURNS):
            src = Path(tmp) / f"{index}.aiff"
            wav = Path(tmp) / f"{index}.wav"
            subprocess.run(["say", "-v", voice, "-o", src, text], check=True)
            subprocess.run(["afconvert", "-f", "WAVE", "-d", "LEI16@16000", "-c", "1", src, wav], check=True)
            with wave.open(str(wav), "rb") as audio:
                frames = audio.readframes(audio.getnframes())
                if (audio.getnchannels(), audio.getsampwidth(), audio.getframerate()) != (1, 2, RATE):
                    raise ValueError("Expected mono PCM16 at 16 kHz")
            if not any(frames) or len(frames) > (SLOT - 1) * RATE * 2:
                raise ValueError(f"Check voice availability and speed for turn {index + 1}")
            start = index * SLOT * RATE * 2
            tracks[side][start:start + len(frames)] = frames
            write(folder / f"turn-{index + 1}.wav", frames)
            print(f"{index * SLOT:02d}s {side:6} {voice:9} {text}")
    for side, frames in tracks.items():
        write(folder / f"{side}.wav", frames)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("Usage: python3 tests/bilingual-call.py NEW_OUTPUT_DIRECTORY")
    generate(Path(sys.argv[1]))
