import { HATCH, HATCH_45, MONO, PHOTO_ASPECT, SERIF, type Vals } from '../derive';
import { Hov } from '../ui';

/**
 * Your own profile, shown the way everybody else's is shown.
 *
 * Deliberately the same card as Discover renders: this is the one screen that
 * says what the board holds about you, and it should not flatter it. The line
 * at the bottom is the whole append-only story in one sentence -- said once,
 * plainly, as how the system works rather than as a warning.
 */
export default function YourProfile({ v }: { v: Vals }) {
  return (
    <div style={{ padding: '34px 36px 60px', maxWidth: '660px', margin: '0 auto' }}>
      <div
        style={{
          display: 'flex',
          alignItems: 'flex-end',
          justifyContent: 'space-between',
          gap: '20px',
          borderBottom: '1px solid #DED7CA',
          paddingBottom: '18px',
          flexWrap: 'wrap',
        }}
      >
        <div>
          <div
            style={{
              fontFamily: MONO,
              fontSize: '10.5px',
              letterSpacing: '.16em',
              color: '#8B8375',
            }}
          >
            YOUR PROFILE
          </div>
          <div
            style={{
              fontFamily: SERIF,
              fontSize: '34px',
              lineHeight: 1.1,
              marginTop: '8px',
            }}
          >
            As everyone else sees it
          </div>
        </div>
        <Hov
          onClick={v.openEdit}
          style={{
            padding: '11px 18px',
            border: '1px solid #221F1B',
            borderRadius: '3px',
            cursor: 'pointer',
            fontSize: '14px',
            fontWeight: 500,
          }}
          hover={{ background: '#221F1B', color: '#FFFDF9' }}
        >
          Edit profile
        </Hov>
      </div>

      {v.savedToast && (
        <div
          style={{
            marginTop: '16px',
            border: `1px solid ${v.savedLine}`,
            background: v.savedBg,
            borderRadius: '3px',
            padding: '10px 14px',
            fontSize: '13px',
            color: v.savedFg,
            animation: 'noticeIn 240ms ease-out',
          }}
        >
          {v.savedLabel}
        </div>
      )}

      <div
        style={{
          background: '#FFFDF9',
          border: '1px solid #E1DACD',
          borderRadius: '4px',
          padding: '24px',
          marginTop: '20px',
        }}
      >
        <div style={{ display: 'flex', gap: '16px', alignItems: 'flex-start' }}>
          <div
            style={{
              width: '64px',
              height: '64px',
              flex: '0 0 64px',
              borderRadius: '50%',
              border: '1px solid #E1DACD',
              overflow: 'hidden',
              position: 'relative',
              background: HATCH_45,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              fontFamily: MONO,
              fontSize: '20px',
              color: '#A79E8E',
            }}
          >
            {v.myNoAvatar && <span>{v.myInitial}</span>}
            {v.myHasAvatar && (
              <img
                src={v.myAvatarUrl}
                alt=""
                style={{
                  position: 'absolute',
                  inset: 0,
                  width: '100%',
                  height: '100%',
                  objectFit: 'cover',
                  display: 'block',
                }}
              />
            )}
          </div>
          <div style={{ flex: 1, minWidth: 0 }}>
            <div
              style={{
                display: 'flex',
                alignItems: 'baseline',
                gap: '9px',
                flexWrap: 'wrap',
              }}
            >
              <span
                style={{
                  fontFamily: SERIF,
                  fontSize: '30px',
                  lineHeight: 1.15,
                }}
              >
                {v.profileName}
              </span>
              <span style={{ fontFamily: MONO, fontSize: '13px', color: '#8B8375' }}>{v.myAge}</span>
            </div>
            <div style={{ fontSize: '14px', color: '#5C5548', marginTop: '8px' }}>{v.myBio}</div>
          </div>
        </div>

        {v.myHasPhotos && (
          <div
            style={{
              display: 'grid',
              gridTemplateColumns: 'repeat(auto-fill,minmax(120px,1fr))',
              gap: '8px',
              marginTop: '18px',
            }}
          >
            {v.myPhotos.map((ph) => (
              <div
                key={ph.key}
                style={{
                  aspectRatio: PHOTO_ASPECT,
                  borderRadius: '3px',
                  border: '1px solid #E1DACD',
                  overflow: 'hidden',
                  position: 'relative',
                  background: HATCH,
                  display: 'flex',
                  alignItems: 'flex-end',
                  padding: '8px',
                }}
              >
                {ph.none && (
                  <span
                    style={{
                      fontFamily: MONO,
                      fontSize: '9px',
                      letterSpacing: '.08em',
                      color: '#A79E8E',
                    }}
                  >
                    {ph.n}
                  </span>
                )}
                {ph.has && (
                  <img
                    src={ph.url}
                    alt=""
                    style={{
                      position: 'absolute',
                      inset: 0,
                      width: '100%',
                      height: '100%',
                      objectFit: 'cover',
                      display: 'block',
                    }}
                  />
                )}
              </div>
            ))}
          </div>
        )}

        {v.myHasPrompts && (
          <div
            style={{
              display: 'flex',
              flexDirection: 'column',
              gap: '14px',
              marginTop: '20px',
            }}
          >
            {v.myPrompts.map((pr) => (
              <div key={pr.key} style={{ borderLeft: '2px solid #E1DACD', paddingLeft: '13px' }}>
                <div
                  style={{
                    fontFamily: MONO,
                    fontSize: '10px',
                    letterSpacing: '.1em',
                    color: '#A79E8E',
                  }}
                >
                  {pr.q}
                </div>
                <div
                  style={{
                    fontFamily: SERIF,
                    fontSize: '19px',
                    lineHeight: 1.4,
                    color: '#3E3930',
                    marginTop: '5px',
                  }}
                >
                  {pr.a}
                </div>
              </div>
            ))}
          </div>
        )}

        {v.myEmpty && (
          <Hov
            onClick={v.openEdit}
            style={{
              marginTop: '20px',
              border: '1px dashed #D2CABA',
              borderRadius: '3px',
              padding: '22px',
              textAlign: 'center',
              cursor: 'pointer',
            }}
            hover={{ borderColor: '#221F1B' }}
          >
            <div style={{ fontSize: '13.5px', color: '#6B6459' }}>Add photos and up to three prompts</div>
            <div style={{ fontSize: '12px', color: '#A79E8E', marginTop: '4px' }}>
              Two photos and one prompt is a real profile. Six is the ceiling, not a target.
            </div>
          </Hov>
        )}
      </div>

      <div
        style={{
          fontSize: '12.5px',
          color: '#8B8375',
          marginTop: '16px',
          maxWidth: '600px',
        }}
      >
        Publishing an update posts a new version. The board is append-only, so every earlier version stays
        readable by anyone who replays it. Showing the newest is a display convention, not a deletion.
      </div>
    </div>
  );
}
