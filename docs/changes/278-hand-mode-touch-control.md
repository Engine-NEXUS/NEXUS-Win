# 278: Hand Mode touch control: point, tap, drag (2026-12-24)

Source: the owner asked for the hand control of `air-draw-91to49.netlify.app`, for clicking, dragging and moving only.
That site has no licence, so its behaviour was studied and written again; none of its code is here.

## What was wrong

- Clicking pinches the index fingertip to the thumb. That moves the finger, and a drag only began after holding for 450 ms.
- A drop landed where the hand was after it let go, not where it was when it began to let go.
- The pointer moved only when a camera picture arrived, about 30 times a second.

## What changed

New setting **Touch Control** (`handTouch`, off by default), Command Hub, Hand Mode. It applies the next time Hand Mode
starts. Starting, pausing (held palm), Esc and "grab the real mouse to stop" work as before.

| Hand | Mouse |
|---|---|
| Two fingers up | The pointer is where the index fingertip points. The middle 70 % of the picture covers the screen the pointer is on |
| Thumb taps the side of the raised fingers | Click. Two quick taps are a double click on the same pixel |
| Thumb stays there, hand moves | Drag, as soon as the hand has moved 1.2 % of the screen |
| Thumb opens | Drop |
| Fist | The pointer waits. It never clicks |

- `hand/touch.rs`: a press needs the thumb to have been open first. It lands where the pointer was before the thumb began to
  close, a drop where it was before the thumb began to open.
- A lost hand keeps holding for up to 0.6 s, then lets go.
- Between pictures the pointer glides on a little (at most 35 ms ahead). It stops as soon as the real mouse moves.
- The mouse-takeover check now looks twice, so it cannot mistake NEXUS's own movement for the owner's. This also applies
  with Touch Control off.
- The camera page also sends the hand's 3-D shape, which the tracker already computed.

With Touch Control on there is no scrolling, right click or tab gesture, and the pointer speed setting is not used. The pointer
stays on the screen it starts on.

## Tested

- A simulated hand with camera shake, at 30 and 15 pictures a second: 20 of 20 taps were one click each, within 14 px of the
  aim on a 1920 px screen; double taps, drags (picked up within 14 px, dropped within 25 px), short losses of the hand, all
  four corners. Moving about, 10 fists and a thumb that was never open gave no click. Run twice, in the Windows build on Wine.
- That found two faults, both fixed: quick taps and quick second taps were missed at 15 pictures a second.
- The tracker NEXUS uses, on 8 public hand photos: open thumbs measure 0.61 to 0.77, a thumb on the finger 0.07 (it presses below
  0.29). A thumb folded over the palm measures 0.34, which is close to the limit.

## Not tested live

No real hand has moved a real mouse with this: there is no camera here. Speed, comfort and false clicks are therefore not known,
which is why it is off by default. PR 94 changes the older pointer in the same files and will need merging by hand.
