import { MONO, type Vals } from '../derive';
import { Hov } from '../ui';

/**
 * The rail card, and the notice that appears once when duty starts.
 *
 * It keeps the same footprint whether or not this device is serving. Duty is
 * per-epoch and arrives unannounced, so the layout must absorb it appearing and
 * disappearing without the app moving underneath the person using it -- and its
 * ending has to read as an ending, not as something being taken away.
 */
export default function DutyCard({ v }: { v: Vals }) {
  return (
    <div style={{ flex: '0 0 auto', marginTop: 'auto', padding: '12px' }}>
      <div
        onClick={v.openDuty}
        style={{
          minHeight: '96px',
          border: `1px solid ${v.dutyLine}`,
          background: v.dutyBg,
          borderRadius: '3px',
          padding: '12px 13px 13px',
          cursor: v.dutyCursor,
          display: 'flex',
          flexDirection: 'column',
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px' }}>
          <span style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.14em', color: '#8B8375' }}>
            EPOCH {v.epoch}
          </span>
          <span style={{ display: 'flex', alignItems: 'center', gap: '5px' }}>
            <span
              style={{
                width: '6px',
                height: '6px',
                borderRadius: '50%',
                background: v.dutyPip,
                animation: v.dutyPipAnim,
              }}
            />
            <span style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.1em', color: v.dutyPipFg }}>
              {v.dutyPipLabel}
            </span>
          </span>
        </div>

        {v.noticeOpen && (
          <div style={{ animation: 'noticeIn 260ms ease-out' }}>
            <div style={{ fontSize: '12.5px', color: '#3E3930', marginTop: '9px', lineHeight: 1.42 }}>
              Sortition drew this device to serve this epoch. Nothing changes about how you use the app — it
              answers pairs in the background until the epoch ends.
            </div>
            <div style={{ display: 'flex', gap: '7px', marginTop: '11px' }}>
              <Hov
                onClick={() => v.dismissNotice({ stopPropagation() {} })}
                style={{
                  flex: 1,
                  height: '31px',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'center',
                  border: '1px solid #C6BDAC',
                  borderRadius: '3px',
                  cursor: 'pointer',
                  fontSize: '12px',
                }}
                hover={{ borderColor: '#221F1B' }}
              >
                Fine
              </Hov>
              <Hov
                onClick={() => v.openDutyFromNotice({ stopPropagation() {} })}
                style={{
                  flex: 1,
                  height: '31px',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'center',
                  border: '1px solid #221F1B',
                  borderRadius: '3px',
                  cursor: 'pointer',
                  fontSize: '12px',
                  fontWeight: 500,
                }}
                hover={{ background: '#221F1B', color: '#FFFDF9' }}
              >
                Details
              </Hov>
            </div>
          </div>
        )}

        {v.dutyLinesOpen && (
          <div style={{ display: 'flex', flexDirection: 'column', flex: 1 }}>
            {/* Two rows, because two things are always true at once and both
                are ordinary: a committee is serving this epoch, and the next
                one is being drawn. The epoch running was settled before it
                began and cannot be joined; the draw below it is the one
                anybody can still affect. Neither is styled as a fault. */}
            <div
              style={{
                fontSize: '13px',
                color: '#3E3930',
                marginTop: '8px',
                lineHeight: 1.35,
                fontWeight: 500,
              }}
            >
              {v.nowHead}
            </div>
            <div style={{ fontSize: '11.5px', color: '#8B8375', marginTop: '3px', lineHeight: 1.4 }}>
              {v.nowSub}
            </div>

            <div style={{ borderTop: '1px solid #E7E1D4', marginTop: '10px', paddingTop: '9px' }}>
              <div
                style={{ fontFamily: MONO, fontSize: '9.5px', letterSpacing: '.12em', color: '#A79E8E' }}
              >
                {v.drawLabel}
              </div>
              <div
                style={{
                  fontSize: '12.5px',
                  color: '#3E3930',
                  marginTop: '4px',
                  lineHeight: 1.35,
                  fontWeight: 500,
                }}
              >
                {v.drawHead}
              </div>
              <div style={{ fontSize: '11.5px', color: '#8B8375', marginTop: '3px', lineHeight: 1.4 }}>
                {v.drawSub}
              </div>

              {v.drawPipsOn && (
                <div style={{ display: 'flex', gap: '3px', marginTop: '9px' }}>
                  {v.drawTicks.map((t) => (
                    <div
                      key={t.key}
                      style={{ flex: 1, height: '4px', borderRadius: '1px', background: t.bg }}
                    />
                  ))}
                </div>
              )}
            </div>

            {/* Drawn for next epoch and not serving yet. The share is being
                derived right now, which is a real thing happening and the
                entire reason the draw runs an epoch ahead. No panel link: the
                committee panel has nothing to show until the term starts, and
                an affordance that does nothing on click is worse than none. */}
            {v.drawnNext && (
              <div style={{ borderTop: '1px solid #E7E1D4', marginTop: '10px', paddingTop: '9px' }}>
                <div style={{ fontSize: '12.5px', color: '#3E3930', lineHeight: 1.35 }}>
                  {v.drawnNextLine}
                </div>
                <div style={{ fontSize: '11.5px', color: '#8B8375', marginTop: '3px', lineHeight: 1.4 }}>
                  {v.drawnNextSub}
                </div>
              </div>
            )}

            {v.serving && (
              <div style={{ borderTop: '1px solid #E7E1D4', marginTop: '11px', paddingTop: '9px' }}>
                <div style={{ fontSize: '12.5px', color: '#3E3930', lineHeight: 1.35 }}>{v.dutyLine1}</div>
                <div style={{ fontSize: '11.5px', color: '#8B8375', marginTop: '3px', lineHeight: 1.4 }}>
                  {v.dutyLine2}
                </div>
                {/* Serving now and drawn again. Without this the boundary reads
                    as the end of duty when it is nothing of the kind. */}
                {v.servingAgain && (
                  <div style={{ fontSize: '11.5px', color: '#8B8375', marginTop: '3px', lineHeight: 1.4 }}>
                    {v.servingAgainLine}
                  </div>
                )}
                <div
                  style={{
                    fontFamily: MONO,
                    fontSize: '10.5px',
                    letterSpacing: '.08em',
                    color: '#1F6F63',
                    paddingTop: '9px',
                  }}
                >
                  OPEN COMMITTEE PANEL →
                </div>
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
