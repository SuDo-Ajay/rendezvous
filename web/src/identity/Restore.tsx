import { MONO, SERIF, type Vals } from '../derive';
import { Hov } from '../ui';

/**
 * Twenty-four boxes, validated as they are filled.
 *
 * Autocomplete and validation both come from the engine's real 2048-word list,
 * so a word that exists here is a word that exists there. Three failures are
 * kept apart because they mean different things: an unknown word is underlined
 * where it sits, a phrase that is all real words but does not check out is
 * reported as a whole -- there is no single word to blame and pretending
 * otherwise would send somebody to correct a word that was right.
 *
 * This is not a login. A phrase that does not match is a different person.
 */
export default function Restore({ v }: { v: Vals }) {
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
      <div style={{ width: '760px', maxWidth: '100%', margin: 'auto 0' }}>
        <div style={{ fontFamily: MONO, fontSize: '10.5px', letterSpacing: '.16em', color: '#8B8375' }}>
          RESTORE
        </div>
        <div style={{ fontFamily: SERIF, fontSize: '40px', lineHeight: 1.1, marginTop: '10px' }}>
          Enter the 24 words.
        </div>
        <div style={{ fontSize: '14px', color: '#6B6459', marginTop: '12px', maxWidth: '520px' }}>
          Paste the whole phrase into any box and it fills the rest.
        </div>

        <div
          style={{
            background: '#FFFDF9',
            border: '1px solid #E1DACD',
            borderRadius: '4px',
            padding: '20px 22px',
            marginTop: '20px',
          }}
        >
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4,1fr)', gap: '9px' }}>
            {v.rwWords.map((w) => (
              <div key={w.key} style={{ position: 'relative' }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: '7px' }}>
                  <span
                    style={{
                      fontFamily: MONO,
                      fontSize: '10.5px',
                      color: '#B0A796',
                      width: '15px',
                      flex: '0 0 15px',
                      textAlign: 'right',
                    }}
                  >
                    {w.n}
                  </span>
                  <input
                    id={w.id}
                    value={w.val}
                    onChange={(e) => w.onIn(e.target.value)}
                    onFocus={w.onFocus}
                    onBlur={w.onBlur}
                    onKeyDown={w.onKey}
                    onPaste={v.onPasteWords}
                    autoComplete="off"
                    spellCheck={false}
                    style={{
                      width: '100%',
                      minWidth: 0,
                      padding: '8px 9px',
                      border: `1px solid ${w.line}`,
                      borderRadius: '3px',
                      background: w.bg,
                      fontFamily: MONO,
                      fontSize: '13px',
                      outline: 'none',
                    }}
                  />
                </div>
                {w.showSug && (
                  <div
                    style={{
                      position: 'absolute',
                      left: '22px',
                      right: 0,
                      top: '100%',
                      marginTop: '3px',
                      zIndex: 5,
                      background: '#FFFDF9',
                      border: '1px solid #221F1B',
                      borderRadius: '3px',
                      overflow: 'hidden',
                      boxShadow: '0 6px 18px rgba(34,31,27,.12)',
                    }}
                  >
                    {w.sugs.map((sg) => (
                      <Hov
                        key={sg.w}
                        onMouseDown={sg.pick}
                        style={{
                          padding: '6px 9px',
                          fontFamily: MONO,
                          fontSize: '12.5px',
                          cursor: 'pointer',
                          borderBottom: '1px solid #F2EDE3',
                        }}
                        hover={{ background: '#F2EDE3' }}
                      >
                        {sg.w}
                      </Hov>
                    ))}
                  </div>
                )}
              </div>
            ))}
          </div>

          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: '14px',
              marginTop: '18px',
              borderTop: '1px solid #EDE7DB',
              paddingTop: '15px',
              flexWrap: 'wrap',
            }}
          >
            <span style={{ fontFamily: MONO, fontSize: '12px', color: '#8B8375' }}>{v.rwFilled}</span>
            {v.rwOk && <span style={{ fontSize: '13px', color: '#1E5A51' }}>These 24 words check out.</span>}
            {v.rwMsgShow && (
              <span
                style={{
                  fontSize: '13px',
                  color: '#8E1B14',
                  flex: 1,
                  textAlign: 'right',
                  minWidth: '240px',
                }}
              >
                {v.rwMsg}
              </span>
            )}
          </div>

          <div
            onClick={v.doRestore}
            style={{
              height: '46px',
              marginTop: '14px',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              borderRadius: '3px',
              cursor: 'pointer',
              fontSize: '14.5px',
              fontWeight: 500,
              background: v.rwBtnBg,
              color: '#FFFDF9',
              border: `1px solid ${v.rwBtnBg}`,
            }}
          >
            Restore this identity
          </div>
        </div>

        <div style={{ border: '1px solid #D9D2C5', borderRadius: '4px', padding: '15px 17px', marginTop: '14px' }}>
          <div style={{ fontSize: '13.5px', color: '#3E3930' }}>Or import a keystore file</div>
          <div style={{ fontSize: '12.5px', color: '#8B8375', marginTop: '5px' }}>
            A file you exported from another device you control. Faster, because the key does not have to be
            re-derived.
          </div>
          <input
            type="file"
            accept="application/json,.json"
            onChange={(e) => v.onImportFile(e.target.files?.[0] ?? null)}
            style={{ marginTop: '11px', fontSize: '12px', color: '#6B6459', maxWidth: '100%' }}
          />
          {v.hasImportMsg && (
            <div style={{ fontSize: '12.5px', color: '#8E1B14', marginTop: '9px' }}>{v.importMsg}</div>
          )}
        </div>

        <Hov
          onClick={v.backToGate}
          style={{
            fontSize: '13px',
            color: '#6B6459',
            marginTop: '16px',
            cursor: 'pointer',
            display: 'inline-block',
            borderBottom: '1px solid #C6BDAC',
          }}
          hover={{ color: '#221F1B' }}
        >
          Back
        </Hov>
      </div>
    </div>
  );
}
