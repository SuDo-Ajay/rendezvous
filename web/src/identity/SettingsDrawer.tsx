import { MONO, SERIF, type Vals } from '../derive';
import { Hov } from '../ui';

/**
 * Identity: reveal the phrase, export or import a keystore, erase the device.
 *
 * The phrase is fetched when it is revealed and dropped when it is hidden or
 * the drawer closes, so it exists only while a person has deliberately put it
 * on screen. Reset says what it destroys, and says it harder when there is no
 * phrase written down to rebuild from.
 */
export default function SettingsDrawer({ v }: { v: Vals }) {
  return (
    <div
      style={{
        position: 'fixed',
        top: 0,
        right: 0,
        bottom: 0,
        width: '432px',
        maxWidth: '100%',
        background: '#F5F2EC',
        borderLeft: '1px solid #D9D2C5',
        boxShadow: '-18px 0 44px rgba(34,31,27,.13)',
        zIndex: 40,
        display: 'flex',
        flexDirection: 'column',
        animation: 'slideIn 220ms cubic-bezier(.2,.7,.3,1)',
      }}
    >
      <div
        style={{
          padding: '20px 22px 16px',
          borderBottom: '1px solid #DED7CA',
          display: 'flex',
          alignItems: 'flex-start',
          justifyContent: 'space-between',
          gap: '14px',
        }}
      >
        <div>
          <div style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.14em', color: '#8B8375' }}>
            IDENTITY
          </div>
          <div style={{ fontFamily: SERIF, fontSize: '26px', lineHeight: 1.15, marginTop: '7px' }}>
            One secret, held here.
          </div>
        </div>
        <Hov
          onClick={v.closeSettings}
          style={{
            flex: '0 0 auto',
            width: '28px',
            height: '28px',
            border: '1px solid #D9D2C5',
            borderRadius: '3px',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            cursor: 'pointer',
            color: '#6B6459',
            fontSize: '15px',
          }}
          hover={{ borderColor: '#221F1B' }}
        >
          ×
        </Hov>
      </div>

      <div style={{ flex: 1, overflowY: 'auto', padding: '20px 22px 28px' }}>
        <div style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.12em', color: '#8B8375' }}>
          USER ID
        </div>
        <div
          style={{
            fontFamily: MONO,
            fontSize: '12.5px',
            color: '#544D42',
            marginTop: '6px',
            wordBreak: 'break-all',
          }}
        >
          {v.idShort}
        </div>

        {/* Stated once, as how the thing works. Not a warning, and not attached
            to the button that would otherwise seem to be undoing something. */}
        <div style={{ borderTop: '1px solid #DED7CA', marginTop: '16px', paddingTop: '14px' }}>
          <div style={{ fontSize: '12.5px', color: '#6B6459' }}>
            Your profile has been published {v.profileVersions}. The board is append-only. Every earlier
            version of your name, bio, age, photos and prompts stays readable by anyone replaying it. Showing
            the newest is a convention, not a deletion.
          </div>
        </div>

        {v.notBackedUp && (
          <div
            style={{
              border: '1px solid #C8843A',
              background: 'rgba(200,132,58,.07)',
              borderRadius: '4px',
              padding: '13px 15px',
              marginTop: '16px',
            }}
          >
            <div style={{ fontSize: '13px', color: '#6B4818' }}>
              You have not written your phrase down yet. Until you do, this identity exists in one browser and
              nowhere else.
            </div>
          </div>
        )}

        <div
          style={{
            border: '1px solid #E1DACD',
            background: '#FFFDF9',
            borderRadius: '4px',
            padding: '16px 17px',
            marginTop: '16px',
          }}
        >
          <div style={{ fontSize: '14.5px', fontWeight: 500 }}>Recovery phrase</div>
          <div style={{ fontSize: '12.5px', color: '#6B6459', marginTop: '5px' }}>
            24 words. Anyone who reads them is you, so do not open this where a screen can be seen or shared.
          </div>

          {v.revealed && (
            <>
              <div style={{ marginTop: '13px', border: '1px solid #221F1B', borderRadius: '3px', overflow: 'hidden' }}>
                <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3,1fr)' }}>
                  {v.phraseCells.map((c) => (
                    <div
                      key={c.key}
                      style={{
                        display: 'flex',
                        alignItems: 'baseline',
                        gap: '6px',
                        padding: '7px 8px',
                        borderRight: '1px solid #EDE7DB',
                        borderBottom: '1px solid #EDE7DB',
                      }}
                    >
                      <span
                        style={{
                          fontFamily: MONO,
                          fontSize: '9.5px',
                          color: '#B0A796',
                          width: '14px',
                          flex: '0 0 14px',
                          textAlign: 'right',
                        }}
                      >
                        {c.n}
                      </span>
                      <span style={{ fontFamily: MONO, fontSize: '12px' }}>{c.w}</span>
                    </div>
                  ))}
                </div>
              </div>
              <div style={{ display: 'flex', gap: '9px', marginTop: '11px' }}>
                <Hov
                  onClick={v.copyPhrase}
                  style={{
                    flex: 1,
                    height: '36px',
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                    border: '1px solid #221F1B',
                    borderRadius: '3px',
                    cursor: 'pointer',
                    fontSize: '12.5px',
                  }}
                  hover={{ background: '#221F1B', color: '#FFFDF9' }}
                >
                  {v.copyLabel}
                </Hov>
                <Hov
                  onClick={v.doHide}
                  style={{
                    flex: 1,
                    height: '36px',
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                    border: '1px solid #C6BDAC',
                    borderRadius: '3px',
                    cursor: 'pointer',
                    fontSize: '12.5px',
                  }}
                  hover={{ borderColor: '#221F1B' }}
                >
                  Hide
                </Hov>
              </div>
              {v.notBackedUp && (
                <Hov
                  onClick={v.markBackedUp}
                  style={{
                    height: '38px',
                    marginTop: '9px',
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                    border: '1px solid #221F1B',
                    background: '#221F1B',
                    color: '#FFFDF9',
                    borderRadius: '3px',
                    cursor: 'pointer',
                    fontSize: '12.5px',
                    fontWeight: 500,
                  }}
                  hover={{ background: '#3A342C' }}
                >
                  I've written them down
                </Hov>
              )}
            </>
          )}

          {v.hideablePhrase && (
            <Hov
              onClick={v.doReveal}
              style={{
                height: '38px',
                marginTop: '13px',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                border: '1px solid #221F1B',
                borderRadius: '3px',
                cursor: 'pointer',
                fontSize: '13px',
                fontWeight: 500,
              }}
              hover={{ background: '#221F1B', color: '#FFFDF9' }}
            >
              Show recovery phrase
            </Hov>
          )}
        </div>

        <div
          style={{
            border: '1px solid #E1DACD',
            background: '#FFFDF9',
            borderRadius: '4px',
            padding: '16px 17px',
            marginTop: '12px',
          }}
        >
          <div style={{ fontSize: '14.5px', fontWeight: 500 }}>Keystore file</div>
          <div style={{ fontSize: '12.5px', color: '#6B6459', marginTop: '5px' }}>
            A convenience for moving to another device you already control. A file sitting in Downloads is
            not a backup, the phrase is the backup.
          </div>
          <Hov
            onClick={v.exportKeystore}
            style={{
              height: '38px',
              marginTop: '12px',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              border: '1px solid #C6BDAC',
              borderRadius: '3px',
              cursor: 'pointer',
              fontSize: '13px',
            }}
            hover={{ borderColor: '#221F1B' }}
          >
            {v.exportLabel}
          </Hov>
          <div style={{ fontSize: '12px', color: '#8B8375', marginTop: '12px' }}>Import a keystore</div>
          <input
            type="file"
            accept="application/json,.json"
            onChange={(e) => v.onImportFile(e.target.files?.[0] ?? null)}
            style={{ marginTop: '7px', fontSize: '12px', color: '#6B6459', maxWidth: '100%' }}
          />
          {v.hasImportMsg && (
            <div style={{ fontSize: '12.5px', color: '#8E1B14', marginTop: '8px' }}>{v.importMsg}</div>
          )}
        </div>

        <div
          style={{
            border: `1px solid ${v.resetWarnLn}`,
            background: v.resetWarnBg,
            borderRadius: '4px',
            padding: '16px 17px',
            marginTop: '12px',
          }}
        >
          <div style={{ fontSize: '14.5px', fontWeight: 500 }}>Reset this device</div>
          <div style={{ fontSize: '12.5px', color: '#6B6459', marginTop: '5px' }}>
            Erases the identity key, your matches and every decision you have made from this browser. What is
            already on the board stays there forever. You simply stop being able to open any of it.
          </div>
          <div style={{ fontSize: '12.5px', color: v.resetWarnFg, marginTop: '8px' }}>{v.resetWarnLine}</div>

          {v.resetIdle && (
            <Hov
              onClick={v.armReset}
              style={{
                height: '38px',
                marginTop: '12px',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                border: '1px solid #C6BDAC',
                borderRadius: '3px',
                cursor: 'pointer',
                fontSize: '13px',
                color: '#8E1B14',
              }}
              hover={{ borderColor: '#B3251C' }}
            >
              Reset this device
            </Hov>
          )}
          {v.resetArmed && (
            <div style={{ display: 'flex', gap: '9px', marginTop: '12px' }}>
              <Hov
                onClick={v.cancelReset}
                style={{
                  flex: 1,
                  height: '38px',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'center',
                  border: '1px solid #C6BDAC',
                  borderRadius: '3px',
                  cursor: 'pointer',
                  fontSize: '12.5px',
                }}
                hover={{ borderColor: '#221F1B' }}
              >
                Keep it
              </Hov>
              <Hov
                onClick={v.doReset}
                style={{
                  flex: 1,
                  height: '38px',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'center',
                  border: '1px solid #B3251C',
                  background: '#B3251C',
                  color: '#FFF',
                  borderRadius: '3px',
                  cursor: 'pointer',
                  fontSize: '12.5px',
                  fontWeight: 500,
                }}
                hover={{ background: '#8E1B14' }}
              >
                Erase everything
              </Hov>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
