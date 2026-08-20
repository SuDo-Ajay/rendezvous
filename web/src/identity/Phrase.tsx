import { useEffect } from 'react';
import { MONO, SERIF, type Vals } from '../derive';
import { Hov } from '../ui';

/**
 * The 24 words, shown for as long as this screen is.
 *
 * They are fetched here and dropped when it closes: they are not in client
 * state, not in the device log, and not in any error. Nothing here says they can
 * be reset or re-sent, because they cannot be.
 *
 * The fetch is on mount rather than on the click that led here, so a reload of
 * this screen comes back with the words instead of an empty grid. They derive
 * from the stored master, so asking again always works.
 */
export default function Phrase({ v }: { v: Vals }) {
  const missing = v.phraseCells.length === 0;
  const { requestPhrase } = v;
  useEffect(() => {
    if (missing) requestPhrase();
  }, [missing, requestPhrase]);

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
      <div style={{ width: '700px', maxWidth: '100%', margin: 'auto 0' }}>
        <div style={{ fontFamily: MONO, fontSize: '10.5px', letterSpacing: '.16em', color: '#8B8375' }}>
          STEP 1 OF 3 · YOUR KEY
        </div>
        <div
          style={{
            fontFamily: SERIF,
            fontSize: '44px',
            lineHeight: 1.06,
            marginTop: '10px',
            maxWidth: '600px',
          }}
        >
          These 24 words are the only copy.
        </div>
        <div style={{ fontSize: '14.5px', color: '#5C5548', marginTop: '14px', maxWidth: '560px' }}>
          They are not a password, they <em>are</em> your identity. Anyone holding them is you. Nobody can
          reset them, re-send them, or look them up, because nobody else has ever had them.
        </div>

        <div
          style={{
            border: '2px solid #221F1B',
            borderRadius: '4px',
            background: '#FFFDF9',
            marginTop: '22px',
            overflow: 'hidden',
          }}
        >
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4,1fr)' }}>
            {v.phraseCells.map((c) => (
              <div
                key={c.key}
                style={{
                  display: 'flex',
                  alignItems: 'baseline',
                  gap: '9px',
                  padding: '12px 14px',
                  borderRight: '1px solid #EDE7DB',
                  borderBottom: '1px solid #EDE7DB',
                }}
              >
                <span
                  style={{
                    fontFamily: MONO,
                    fontSize: '10.5px',
                    color: '#B0A796',
                    width: '16px',
                    flex: '0 0 16px',
                    textAlign: 'right',
                  }}
                >
                  {c.n}
                </span>
                <span style={{ fontFamily: MONO, fontSize: '15px', color: '#221F1B' }}>{c.w}</span>
              </div>
            ))}
          </div>
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: '12px',
              padding: '13px 15px',
              flexWrap: 'wrap',
            }}
          >
            <Hov
              onClick={v.copyPhrase}
              style={{
                padding: '9px 14px',
                border: '1px solid #221F1B',
                borderRadius: '3px',
                cursor: 'pointer',
                fontSize: '13px',
                fontWeight: 500,
              }}
              hover={{ background: '#221F1B', color: '#FFFDF9' }}
            >
              {v.copyLabel}
            </Hov>
            <div style={{ fontSize: '12px', color: '#8B8375', flex: 1, minWidth: '220px' }}>
              Written on paper it stays where you put it. A screenshot goes into your photo library and syncs
              to whatever cloud that library uses.
            </div>
          </div>
        </div>

        <div style={{ display: 'flex', gap: '12px', marginTop: '18px', flexWrap: 'wrap' }}>
          <Hov
            onClick={v.toVerify}
            style={{
              flex: 1,
              minWidth: '220px',
              height: '48px',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              border: '1px solid #221F1B',
              background: '#221F1B',
              color: '#FFFDF9',
              borderRadius: '3px',
              cursor: 'pointer',
              fontSize: '14.5px',
              fontWeight: 500,
            }}
            hover={{ background: '#3A342C' }}
          >
            I've written them down
          </Hov>
        </div>

        <div style={{ border: '1px solid #D9D2C5', borderRadius: '4px', padding: '14px 16px', marginTop: '12px' }}>
          <Hov
            onClick={v.skipBackup}
            style={{
              fontSize: '13.5px',
              color: '#6B6459',
              cursor: 'pointer',
              borderBottom: '1px solid #C6BDAC',
              display: 'inline-block',
            }}
            hover={{ color: '#221F1B' }}
          >
            Skip for now
          </Hov>
          <div style={{ fontSize: '12.5px', color: '#8B8375', marginTop: '7px' }}>
            If you skip and this browser's data is cleared before you save them, the identity is gone. The
            matches are unreachable and the decisions cannot be made again. The phrase stays available under
            Identity in the sidebar until then.
          </div>
        </div>
      </div>
    </div>
  );
}
