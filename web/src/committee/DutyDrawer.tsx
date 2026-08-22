import { MONO, SERIF, type Vals } from '../derive';
import { Hov } from '../ui';

/**
 * The committee surface. Secondary by construction: it slides over, it closes,
 * and matchmaking carries on underneath it the whole time.
 *
 * There is not a name anywhere in here, and that is the interesting part rather
 * than an omission -- a member computing over a pair genuinely cannot tell who
 * is in it, what either of them answered, or whether it came out a match. The
 * truncated pair id is the whole of what it knows.
 */
export default function DutyDrawer({ v }: { v: Vals }) {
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
            COMMITTEE DUTY · EPOCH {v.epoch}
          </div>
          <div style={{ fontFamily: SERIF, fontSize: '26px', lineHeight: 1.15, marginTop: '7px' }}>
            {v.dutyTitle}
          </div>
        </div>
        <Hov
          onClick={v.closeDuty}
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
        <div style={{ fontSize: '13.5px', color: '#5C5548' }}>
          Sortition — a verifiable random draw — picked three devices for this epoch. Nobody applies and
          nobody chooses. That is the point: if a device could put itself on the committee, it would simply do
          so for the pairs it wanted to read.
        </div>

        <div
          style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr', gap: '8px', marginTop: '18px' }}
        >
          {v.slots.map((s) => (
            <div
              key={s.i}
              style={{
                border: `1px solid ${s.line}`,
                background: s.bg,
                borderRadius: '3px',
                padding: '12px 12px 11px',
              }}
            >
              <div style={{ fontFamily: MONO, fontSize: '9.5px', letterSpacing: '.12em', color: s.dim }}>
                MEMBER {s.n}
              </div>
              <div style={{ fontSize: '13px', fontWeight: 500, marginTop: '7px', color: s.fg }}>
                {s.label}
              </div>
              <div style={{ fontSize: '11px', color: s.dim, marginTop: '3px', lineHeight: 1.35 }}>
                {s.sub}
              </div>
            </div>
          ))}
        </div>

        {v.keygenRunning && (
          <div
            style={{
              border: '1px solid #E1DACD',
              background: '#FFFDF9',
              borderRadius: '4px',
              marginTop: '14px',
              overflow: 'hidden',
            }}
          >
            <div style={{ height: '3px', background: '#EDE7DB', overflow: 'hidden' }}>
              <div
                style={{
                  height: '3px',
                  width: '22%',
                  background: '#1F6F63',
                  animation: 'scanx 1.6s cubic-bezier(.45,0,.55,1) infinite',
                }}
              />
            </div>
            <div style={{ padding: '15px 16px 16px' }}>
              <div style={{ fontSize: '13.5px', color: '#3E3930' }}>{v.kgTitle}</div>
              <div style={{ fontSize: '12px', color: '#8B8375', marginTop: '5px' }}>{v.kgSub}</div>
              <div style={{ marginTop: '12px' }}>
                {v.kgStages.map((s) => (
                  <div
                    key={s.key}
                    style={{ display: 'flex', alignItems: 'center', gap: '10px', padding: '5px 0' }}
                  >
                    <div
                      style={{
                        width: '13px',
                        height: '13px',
                        flex: '0 0 13px',
                        borderRadius: '50%',
                        border: `1px solid ${s.line}`,
                        background: s.dotBg,
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        fontSize: '8px',
                        color: '#FFFDF9',
                        animation: s.anim,
                      }}
                    >
                      {s.mark}
                    </div>
                    <div style={{ flex: 1, fontSize: '12.5px', color: s.fg }}>{s.label}</div>
                    <div style={{ fontFamily: MONO, fontSize: '11px', color: '#A79E8E' }}>{s.right}</div>
                  </div>
                ))}
              </div>
              <div
                style={{
                  display: 'flex',
                  gap: '22px',
                  marginTop: '12px',
                  borderTop: '1px solid #EDE7DB',
                  paddingTop: '11px',
                }}
              >
                <div>
                  <div
                    style={{ fontFamily: MONO, fontSize: '9.5px', letterSpacing: '.12em', color: '#8B8375' }}
                  >
                    ELAPSED
                  </div>
                  <div
                    style={{
                      fontFamily: MONO,
                      fontSize: '17px',
                      marginTop: '2px',
                      fontVariantNumeric: 'tabular-nums',
                    }}
                  >
                    {v.kgElapsed}
                  </div>
                </div>
                <div>
                  <div
                    style={{ fontFamily: MONO, fontSize: '9.5px', letterSpacing: '.12em', color: '#8B8375' }}
                  >
                    MODULUS
                  </div>
                  <div style={{ fontFamily: MONO, fontSize: '17px', marginTop: '2px' }}>
                    {v.modulusLabel}
                  </div>
                </div>
              </div>
            </div>
          </div>
        )}

        <div style={{ display: 'flex', gap: '10px', marginTop: '14px', flexWrap: 'wrap' }}>
          <div
            style={{
              border: '1px solid #E1DACD',
              background: '#FFFDF9',
              borderRadius: '4px',
              padding: '13px 15px',
              flex: '1 1 130px',
            }}
          >
            <div style={{ fontFamily: MONO, fontSize: '9.5px', letterSpacing: '.12em', color: '#8B8375' }}>
              PAIRS SERVED
            </div>
            <div style={{ fontFamily: MONO, fontSize: '24px', marginTop: '4px' }}>{v.pairsServed}</div>
            <div style={{ fontSize: '11px', color: '#8B8375', marginTop: '2px' }}>{v.pairsServedSub}</div>
          </div>
          <div
            style={{
              border: '1px solid #E1DACD',
              background: '#FFFDF9',
              borderRadius: '4px',
              padding: '13px 15px',
              flex: '1 1 130px',
            }}
          >
            <div style={{ fontFamily: MONO, fontSize: '9.5px', letterSpacing: '.12em', color: '#8B8375' }}>
              ROSTER
            </div>
            <div style={{ fontFamily: MONO, fontSize: '24px', marginTop: '4px' }}>
              {v.rosterSize}
              <span style={{ fontSize: '14px', color: '#A79E8E' }}>/3</span>
            </div>
            <div style={{ fontSize: '11px', color: '#8B8375', marginTop: '2px' }}>{v.rosterLabel}</div>
          </div>
        </div>

        {v.isDeOwner && (
          <div
            style={{
              border: '1px solid #1F6F63',
              background: 'rgba(31,111,99,.06)',
              borderRadius: '4px',
              padding: '13px 15px',
              marginTop: '10px',
            }}
          >
            <div style={{ fontFamily: MONO, fontSize: '9.5px', letterSpacing: '.12em', color: '#1F6F63' }}>
              δE OWNER
            </div>
            <div style={{ fontSize: '12.5px', color: '#1E5A51', marginTop: '6px' }}>
              This device holds the one term of the computation that neither of the other two has.
            </div>
          </div>
        )}

        <div
          style={{
            fontFamily: MONO,
            fontSize: '10px',
            letterSpacing: '.14em',
            color: '#8B8375',
            marginTop: '22px',
          }}
        >
          PAIRS IN FLIGHT
        </div>
        <div style={{ fontSize: '12px', color: '#8B8375', marginTop: '5px' }}>
          An opaque identifier and two ciphertexts. This device computes its share and posts it back. It never
          learns who is in a pair, what either of them answered, or whether the result was a match.
        </div>

        <div
          style={{
            border: '1px solid #E1DACD',
            background: '#FFFDF9',
            borderRadius: '4px',
            marginTop: '11px',
            overflow: 'hidden',
          }}
        >
          {v.noPairs && (
            <div style={{ padding: '20px 16px', textAlign: 'center', fontSize: '12.5px', color: '#A79E8E' }}>
              {v.noPairsLabel}
            </div>
          )}
          {v.servingPairs.map((sp) => (
            <div
              key={sp.key}
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: '12px',
                padding: '11px 15px',
                borderBottom: '1px solid #F2EDE3',
              }}
            >
              <span style={{ fontFamily: MONO, fontSize: '12px', color: '#5C5548' }}>{sp.short}</span>
              <span style={{ display: 'flex', alignItems: 'center', gap: '5px' }}>
                {sp.rounds.map((rd) => (
                  <span
                    key={rd.label}
                    style={{
                      fontFamily: MONO,
                      fontSize: '9.5px',
                      letterSpacing: '.06em',
                      padding: '2px 6px',
                      borderRadius: '2px',
                      border: `1px solid ${rd.line}`,
                      background: rd.bg,
                      color: rd.fg,
                    }}
                  >
                    {rd.label}
                  </span>
                ))}
              </span>
            </div>
          ))}
        </div>

        <div
          style={{
            fontSize: '12px',
            color: '#8B8375',
            marginTop: '18px',
            borderTop: '1px solid #DED7CA',
            paddingTop: '14px',
          }}
        >
          {v.dutyEndsLine}
        </div>
      </div>
    </div>
  );
}
