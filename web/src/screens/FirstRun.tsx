import { MONO, SERIF, SANS, type Vals } from '../derive';

/**
 * The whole of setup. One screen, one action, and a warning that says plainly
 * which half of this app is private and which half is not.
 */
export default function FirstRun({ v }: { v: Vals }) {
  return (
    <div
      style={{
        position: 'fixed',
        inset: 0,
        background: '#EFEBE3',
        zIndex: 50,
        overflow: 'auto',
        display: 'flex',
        alignItems: 'flex-start',
        justifyContent: 'center',
        padding: '40px 20px',
      }}
    >
      <div style={{ width: '560px', maxWidth: '100%', margin: 'auto 0' }}>
        <div style={{ fontFamily: MONO, fontSize: '10.5px', letterSpacing: '.16em', color: '#8B8375' }}>
          STEP 3 OF 3 · PUBLISH PROFILE
        </div>
        <div style={{ fontFamily: SERIF, fontSize: '40px', lineHeight: 1.1, marginTop: '10px' }}>
          Say who you are, publicly.
        </div>
        <div style={{ fontSize: '14px', color: '#6B6459', marginTop: '12px', maxWidth: '480px' }}>
          The last step. Everything from here on is signed by the key you just saved.
        </div>

        <div
          style={{
            border: '1px solid #C8843A',
            background: 'rgba(200,132,58,.07)',
            borderRadius: '4px',
            padding: '15px 17px',
            marginTop: '20px',
          }}
        >
          <div style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.12em', color: '#8A5A20' }}>
            THIS PART IS NOT PRIVATE
          </div>
          <div style={{ fontSize: '13px', color: '#6B4818', marginTop: '7px' }}>
            Your name, bio, photos and age are written to the board in the clear. Every device replays them.
            Editing later adds a new version rather than removing the old one, so earlier versions stay
            readable forever. Only your like or pass is protected.
          </div>
        </div>

        <div
          style={{
            background: '#FFFDF9',
            border: '1px solid #E1DACD',
            borderRadius: '4px',
            padding: '22px 24px',
            marginTop: '16px',
            display: 'flex',
            flexDirection: 'column',
            gap: '18px',
          }}
        >
          <div>
            <div style={{ display: 'flex', justifyContent: 'space-between' }}>
              <span style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.12em', color: '#8B8375' }}>
                DISPLAY NAME
              </span>
              <span style={{ fontFamily: MONO, fontSize: '10px', color: '#A79E8E' }}>{v.nameCount}</span>
            </div>
            <input
              value={v.pName}
              onChange={(e) => v.onName(e.target.value)}
              placeholder="Ada"
              style={{
                width: '100%',
                marginTop: '7px',
                padding: '11px 12px',
                border: '1px solid #D9D2C5',
                borderRadius: '3px',
                background: '#F7F3EA',
                fontSize: '14px',
                outline: 'none',
              }}
            />
          </div>

          <div>
            <div style={{ display: 'flex', justifyContent: 'space-between' }}>
              <span style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.12em', color: '#8B8375' }}>
                BIO
              </span>
              <span style={{ fontFamily: MONO, fontSize: '10px', color: '#A79E8E' }}>{v.bioCount}</span>
            </div>
            <textarea
              value={v.pBio}
              onChange={(e) => v.onBio(e.target.value)}
              rows={3}
              placeholder="Optional."
              style={{
                width: '100%',
                marginTop: '7px',
                padding: '11px 12px',
                border: '1px solid #D9D2C5',
                borderRadius: '3px',
                background: '#F7F3EA',
                fontSize: '14px',
                outline: 'none',
                resize: 'vertical',
                fontFamily: SANS,
              }}
            />
          </div>

          {/* Asked once, kept here, and never published. What goes on the board
              is the age it works out to -- one of eighty values rather than one
              of thirty thousand. */}
          <div style={{ borderTop: '1px solid #EDE7DB', paddingTop: '18px' }}>
            <div style={{ display: 'flex', alignItems: 'baseline', justifyContent: 'space-between', gap: '12px' }}>
              <span style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.12em', color: '#8B8375' }}>
                DATE OF BIRTH · REQUIRED
              </span>
              <span style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.08em', color: '#1F6F63' }}>
                STAYS ON THIS DEVICE
              </span>
            </div>

            <div style={{ display: 'flex', gap: '9px', alignItems: 'flex-end', marginTop: '9px' }}>
              {(
                [
                  { key: 'D' as const, label: 'DAY', value: v.dobD, on: v.onDobD, ph: '04', w: '62px' },
                  { key: 'M' as const, label: 'MONTH', value: v.dobM, on: v.onDobM, ph: '11', w: '62px' },
                  { key: 'Y' as const, label: 'YEAR', value: v.dobY, on: v.onDobY, ph: '1993', w: '86px' },
                ]
              ).map((f) => (
                <div key={f.key} style={{ flex: `0 0 ${f.w}` }}>
                  <div style={{ fontFamily: MONO, fontSize: '9.5px', color: '#A79E8E' }}>{f.label}</div>
                  <input
                    value={f.value}
                    onChange={(e) => f.on(e.target.value)}
                    onBlur={v.onDobBlur}
                    placeholder={f.ph}
                    inputMode="numeric"
                    style={{
                      width: '100%',
                      marginTop: '5px',
                      padding: '11px 12px',
                      border: `1px solid ${v.dobLine}`,
                      borderRadius: '3px',
                      background: '#F7F3EA',
                      fontFamily: MONO,
                      fontSize: '14px',
                      outline: 'none',
                      textAlign: 'center',
                    }}
                  />
                </div>
              ))}
              {v.dobAgeShown && (
                <div style={{ flex: 1, paddingBottom: '11px', fontSize: '13px', color: '#6B6459' }}>
                  Publishes as <b>{v.dobAgeLabel}</b>
                </div>
              )}
            </div>

            {v.dobInvalid && (
              <div style={{ fontSize: '12.5px', color: '#8A5A20', marginTop: '9px' }}>
                That isn't a date. Check the day and month.
              </div>
            )}

            {v.dobUnder && (
              <div
                style={{
                  border: '1px solid #B3251C',
                  background: 'rgba(179,37,28,.05)',
                  borderRadius: '3px',
                  padding: '11px 13px',
                  marginTop: '10px',
                }}
              >
                <div style={{ fontSize: '13px', color: '#8E1B14' }}>{v.dobUnderMsg}</div>
              </div>
            )}

            <div style={{ fontSize: '12.5px', color: '#6B6459', marginTop: '11px' }}>
              Only the age goes on the board.
            </div>
            <div style={{ fontSize: '12.5px', color: '#8B8375', marginTop: '8px' }}>
              Asked once, and not offered again in the editor. Nothing checks it. Nobody is verified here,
              and the age shown is simply what you typed, moving on as birthdays pass.
            </div>
          </div>

          <div
            onClick={v.postProfile}
            style={{
              height: '46px',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              borderRadius: '3px',
              cursor: 'pointer',
              fontSize: '14.5px',
              fontWeight: 500,
              background: v.postBg,
              color: '#FFFDF9',
              border: `1px solid ${v.postBg}`,
            }}
          >
            Publish to the board
          </div>
        </div>
      </div>
    </div>
  );
}
