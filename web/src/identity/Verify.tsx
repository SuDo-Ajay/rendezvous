import { MONO, SERIF, type Vals } from '../derive';
import { Hov } from '../ui';

/**
 * Three words read back.
 *
 * Entirely local: the words typed here are compared against the list still on
 * this device from the previous screen. Nothing is sent, and getting it wrong
 * does nothing at all except decline to move on. Adopting the phrase to test it
 * would rebuild the identity that is already running, for no reason.
 */
export default function Verify({ v }: { v: Vals }) {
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
          STEP 2 OF 3 · CONFIRM
        </div>
        <div style={{ fontFamily: SERIF, fontSize: '40px', lineHeight: 1.1, marginTop: '10px' }}>
          Read three of them back.
        </div>
        <div style={{ fontSize: '14px', color: '#6B6459', marginTop: '12px', maxWidth: '470px' }}>
          Words {v.vSlotLabel} from the list you just saved. This is the only check there will ever be. After
          this, nobody can tell you whether your copy is right.
        </div>

        <div
          style={{
            background: '#FFFDF9',
            border: '1px solid #E1DACD',
            borderRadius: '4px',
            padding: '22px 24px',
            marginTop: '22px',
            display: 'flex',
            flexDirection: 'column',
            gap: '16px',
          }}
        >
          {v.vFields.map((f) => (
            <div key={f.key}>
              <div style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.12em', color: '#8B8375' }}>
                {f.label}
              </div>
              <div style={{ position: 'relative', marginTop: '7px' }}>
                <input
                  value={f.val}
                  onChange={(e) => f.onIn(e.target.value)}
                  autoComplete="off"
                  spellCheck={false}
                  style={{
                    width: '100%',
                    padding: '11px 34px 11px 12px',
                    border: `1px solid ${f.line}`,
                    borderRadius: '3px',
                    background: '#F7F3EA',
                    fontFamily: MONO,
                    fontSize: '14px',
                    outline: 'none',
                  }}
                />
                <span style={{ position: 'absolute', right: '12px', top: '11px', color: '#1F6F63', fontSize: '14px' }}>
                  {f.mark}
                </span>
              </div>
            </div>
          ))}
          <div
            onClick={v.confirmBackup}
            style={{
              height: '46px',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              borderRadius: '3px',
              cursor: v.vCursor,
              fontSize: '14.5px',
              fontWeight: 500,
              background: v.vBg,
              color: '#FFFDF9',
              border: `1px solid ${v.vBg}`,
            }}
          >
            Confirm and continue
          </div>
        </div>

        <Hov
          onClick={v.backToPhrase}
          style={{
            fontSize: '13px',
            color: '#6B6459',
            marginTop: '14px',
            cursor: 'pointer',
            display: 'inline-block',
            borderBottom: '1px solid #C6BDAC',
          }}
          hover={{ color: '#221F1B' }}
        >
          Show me the words again
        </Hov>
      </div>
    </div>
  );
}
