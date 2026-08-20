import { MONO, PHOTO_ASPECT, SERIF, type Vals } from '../derive';
import { Hov } from '../ui';

/**
 * Framing a photo before it is published.
 *
 * The frame is 4:5 and the sliders move the image behind it, so the rectangle
 * on screen is exactly the rectangle the canvas is about to draw. Nothing is
 * added to the gallery until "Use this crop": cancelling here leaves the
 * profile precisely as it was, and the file that was chosen has not gone
 * anywhere at all.
 *
 * The line at the bottom is the one thing worth saying plainly on this screen.
 * What gets published is the WebP this device just made, at the size it says.
 * The original stays on the device, which is the reason there is a size limit
 * to begin with.
 */
export default function PhotoCropper({ v }: { v: Vals }) {
  return (
    <div
      onClick={v.cancelCrop}
      style={{
        position: 'fixed',
        inset: 0,
        zIndex: 58,
        background: 'rgba(34,31,27,.5)',
        display: 'flex',
        alignItems: 'flex-start',
        justifyContent: 'center',
        padding: '36px 20px',
        overflow: 'auto',
      }}
    >
      <div
        onClick={(e) => e.stopPropagation()}
        style={{
          width: '440px',
          maxWidth: '100%',
          margin: 'auto 0',
          background: '#F5F2EC',
          border: '1px solid #D9D2C5',
          borderRadius: '5px',
          boxShadow: '0 26px 70px rgba(34,31,27,.3)',
          overflow: 'hidden',
        }}
      >
        <div style={{ padding: '18px 20px 14px', borderBottom: '1px solid #DED7CA' }}>
          <div style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.14em', color: '#8B8375' }}>
            CROP TO 4:5
          </div>
          <div style={{ fontFamily: SERIF, fontSize: '23px', lineHeight: 1.2, marginTop: '6px' }}>
            Frame it.
          </div>
        </div>

        <div style={{ padding: '18px 20px 20px' }}>
          <div
            style={{
              width: '100%',
              maxWidth: '264px',
              margin: '0 auto',
              aspectRatio: PHOTO_ASPECT,
              border: '1px solid #C6BDAC',
              borderRadius: '3px',
              overflow: 'hidden',
              backgroundColor: '#EFE9DD',
              position: 'relative',
            }}
          >
            <img src={v.cropSrc} alt="" style={v.cropImgStyle} />
          </div>

          <div style={{ marginTop: '16px', display: 'flex', flexDirection: 'column', gap: '11px' }}>
            <div>
              <span
                style={{ fontFamily: MONO, fontSize: '9.5px', letterSpacing: '.1em', color: '#8B8375' }}
              >
                ZOOM
              </span>
              <input
                type="range"
                min={1}
                max={3}
                step={0.02}
                value={v.cropZoom}
                onChange={(e) => v.setZoom(Number(e.target.value))}
                style={{ width: '100%', marginTop: '5px', accentColor: '#1F6F63' }}
              />
            </div>
            <div style={{ display: 'flex', gap: '12px' }}>
              <div style={{ flex: 1 }}>
                <span
                  style={{ fontFamily: MONO, fontSize: '9.5px', letterSpacing: '.1em', color: '#8B8375' }}
                >
                  HORIZONTAL
                </span>
                <input
                  type="range"
                  min={0}
                  max={1}
                  step={0.01}
                  value={v.cropOx}
                  onChange={(e) => v.setOx(Number(e.target.value))}
                  style={{ width: '100%', marginTop: '5px', accentColor: '#1F6F63' }}
                />
              </div>
              <div style={{ flex: 1 }}>
                <span
                  style={{ fontFamily: MONO, fontSize: '9.5px', letterSpacing: '.1em', color: '#8B8375' }}
                >
                  VERTICAL
                </span>
                <input
                  type="range"
                  min={0}
                  max={1}
                  step={0.01}
                  value={v.cropOy}
                  onChange={(e) => v.setOy(Number(e.target.value))}
                  style={{ width: '100%', marginTop: '5px', accentColor: '#1F6F63' }}
                />
              </div>
            </div>
          </div>

          {/* The design writes 1080×1350 as a constant. It is the ceiling, not
              a promise: a crop smaller than that is published at its own size
              rather than blown up, so the number here is the one that gets
              posted. The room left is worth saying too — the budget card is
              behind this card while it is open. */}
          <div style={{ fontSize: '11.5px', color: '#8B8375', marginTop: '14px' }}>
            {v.cropOrig} original — published as a {v.cropOut} WebP, re-encoded here to fit the {v.cropRoom}{' '}
            left for it. The file you picked never leaves this device.
          </div>

          {/* A refusal is about size and nothing else, and it belongs here
              rather than behind the cropper: Cancel is the next thing to hand,
              and leaving one of the others out is what makes room. */}
          {v.hasPhotoMsg && (
            <div
              style={{
                marginTop: '12px',
                border: '1px solid #E1DACD',
                background: '#FFFDF9',
                borderRadius: '3px',
                padding: '11px 12px',
                fontSize: '12px',
                color: '#5C5548',
                lineHeight: 1.4,
              }}
            >
              {v.photoMsg}
            </div>
          )}

          <div style={{ display: 'flex', gap: '10px', marginTop: '16px' }}>
            <Hov
              onClick={v.cancelCrop}
              style={{
                flex: 1,
                height: '42px',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                border: '1px solid #C6BDAC',
                borderRadius: '3px',
                cursor: 'pointer',
                fontSize: '13.5px',
              }}
              hover={{ borderColor: '#221F1B' }}
            >
              Cancel
            </Hov>
            <Hov
              onClick={v.commitCrop}
              style={{
                flex: 1,
                height: '42px',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                border: '1px solid #221F1B',
                background: '#221F1B',
                color: '#FFFDF9',
                borderRadius: '3px',
                cursor: 'pointer',
                fontSize: '13.5px',
                fontWeight: 500,
              }}
              hover={{ background: '#3A342C' }}
            >
              {v.photoBusy ? 'Encoding…' : 'Use this crop'}
            </Hov>
          </div>
        </div>
      </div>
    </div>
  );
}
