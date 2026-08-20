import { MONO, SERIF, type Vals } from '../derive';
import { Hov } from '../ui';

/**
 * The screen the whole argument is made on.
 *
 * Every row here comes from the board and nothing on it is joined against the
 * directory: `author_hex` on a decision post is a per-pair pseudonym, generated
 * fresh and never reused, and a helpful name beside it would quietly undo the
 * protocol. Truncated hex only, for everyone, always -- including this device.
 */
export default function BulletinBoard({ v }: { v: Vals }) {
  return (
    <div style={{ padding: '28px 30px 30px' }}>
      {v.tampered && (
        <div
          style={{
            borderRadius: '4px',
            overflow: 'hidden',
            marginBottom: '16px',
            border: '1px solid #B3251C',
          }}
        >
          <div
            style={{
              animation: 'alarmband 1.6s ease-in-out infinite',
              color: '#FFF',
              padding: '12px 18px',
              fontSize: '14px',
              fontWeight: 600,
              letterSpacing: '.01em',
            }}
          >
            The board served two different histories.
          </div>
          <div
            style={{
              background: '#FDF1F0',
              padding: '14px 18px',
              fontSize: '13px',
              color: '#5C1712',
              maxWidth: '820px',
            }}
          >
            A record that was already in the log has changed. Every device keeps a fingerprint of the whole
            history; ours no longer matches what the board is now serving. Nothing below can be trusted, and
            no decision should be submitted until this is resolved.
          </div>
        </div>
      )}

      <div style={{ display: 'flex', flexWrap: 'wrap', gap: '16px', alignItems: 'stretch' }}>
        <div
          style={{
            background: '#171614',
            border: '1px solid #2C2A26',
            borderRadius: '4px',
            display: 'flex',
            flexDirection: 'column',
            flex: '1 1 540px',
            minWidth: 0,
            height: 'calc(100vh - 88px)',
            minHeight: '520px',
            overflow: 'hidden',
          }}
        >
          <div style={{ padding: '16px 18px 14px', borderBottom: '1px solid #2C2A26' }}>
            <div
              style={{
                display: 'flex',
                alignItems: 'flex-end',
                justifyContent: 'space-between',
                gap: '16px',
              }}
            >
              <div>
                <div style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.16em', color: '#8E877B' }}>
                  PUBLIC LOG · WHAT EVERY DEVICE SEES
                </div>
                <div style={{ fontFamily: SERIF, fontSize: '24px', color: '#EDE7DB', marginTop: '5px' }}>
                  Every decision here is authored by nobody.
                </div>
              </div>
              <div style={{ textAlign: 'right', flex: '0 0 auto' }}>
                <div
                  style={{
                    fontFamily: MONO,
                    fontSize: '20px',
                    color: '#EDE7DB',
                    fontVariantNumeric: 'tabular-nums',
                  }}
                >
                  {v.chainLen}
                </div>
                <div style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.1em', color: '#8E877B' }}>
                  POSTS
                </div>
              </div>
            </div>
            <div style={{ fontSize: '12.5px', color: '#9A9285', marginTop: '9px', maxWidth: '720px' }}>
              Registration and profile posts are signed by a real identity key and carry public data, that
              part was never private. Every post carrying a <span style={{ color: '#4FBFA8' }}>decision</span>{' '}
              is authored by a per-pair pseudonym, generated fresh and never reused.
            </div>
          </div>

          <div
            style={{
              padding: '11px 18px',
              borderBottom: '1px solid #2C2A26',
              display: 'flex',
              alignItems: 'center',
              gap: '8px',
              flexWrap: 'wrap',
            }}
          >
            {v.filterChips.map((f) => (
              <div
                key={f.key}
                onClick={f.toggle}
                style={{
                  padding: '4px 9px',
                  borderRadius: '2px',
                  cursor: 'pointer',
                  fontFamily: MONO,
                  fontSize: '10.5px',
                  letterSpacing: '.05em',
                  border: `1px solid ${f.line}`,
                  background: f.bg,
                  color: f.fg,
                }}
              >
                {f.label}
              </div>
            ))}
            {v.canTrace && (
              <div
                onClick={v.toggleTrace}
                style={{
                  marginLeft: 'auto',
                  padding: '4px 10px',
                  borderRadius: '2px',
                  cursor: 'pointer',
                  fontFamily: MONO,
                  fontSize: '10.5px',
                  letterSpacing: '.05em',
                  border: `1px solid ${v.traceLine}`,
                  background: v.traceBg,
                  color: v.traceFg,
                }}
              >
                TRACE MY LAST DECISION
              </div>
            )}
          </div>

          {v.traceOn && (
            <div
              style={{
                padding: '11px 18px',
                background: 'rgba(79,191,168,.07)',
                borderBottom: '1px solid #2C2A26',
                fontSize: '12.5px',
                color: '#BDD9D1',
              }}
            >
              {v.traceNote}
            </div>
          )}

          <div
            style={{
              display: 'grid',
              gridTemplateColumns: '52px 92px 118px 1fr 1fr 62px',
              gap: '12px',
              padding: '8px 18px',
              borderBottom: '1px solid #2C2A26',
              fontFamily: MONO,
              fontSize: '9.5px',
              letterSpacing: '.12em',
              color: '#6E6960',
            }}
          >
            <div>SEQ</div>
            <div>TIME</div>
            <div>KIND</div>
            <div>AUTHOR</div>
            <div>PAIR</div>
            <div style={{ textAlign: 'right' }}>BYTES</div>
          </div>

          <div style={{ flex: '1 1 auto', minHeight: '200px', overflowY: 'auto', overflowX: 'hidden' }}>
            {v.rows.map((r) => (
              <Hov
                key={r.key}
                onClick={r.open}
                style={{
                  display: 'grid',
                  gridTemplateColumns: '52px 92px 118px 1fr 1fr 62px',
                  gap: '12px',
                  alignItems: 'center',
                  padding: `${v.rowPad} 18px`,
                  borderBottom: '1px solid #201F1C',
                  fontFamily: MONO,
                  fontSize: v.rowFont,
                  opacity: r.op,
                  animation: r.anim,
                  boxShadow: r.trace,
                  background: r.rowBg,
                  cursor: 'pointer',
                }}
                hover={{ background: 'rgba(237,231,219,.06)' }}
              >
                <div style={{ color: '#6E6960', fontVariantNumeric: 'tabular-nums' }}>{r.seqLabel}</div>
                <div style={{ color: '#8E877B', fontVariantNumeric: 'tabular-nums' }}>{r.timeLabel}</div>
                <div style={{ display: 'flex', alignItems: 'center', gap: '6px', minWidth: 0 }}>
                  <span
                    style={{
                      width: '5px',
                      height: '5px',
                      borderRadius: '50%',
                      flex: '0 0 5px',
                      background: r.kindColor,
                    }}
                  />
                  <span
                    style={{
                      color: r.kindColor,
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {r.kind}
                  </span>
                </div>
                <div
                  style={{
                    color: '#B9B2A5',
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                    whiteSpace: 'nowrap',
                  }}
                >
                  {r.authorShort}
                </div>
                <div
                  style={{
                    color: '#8E877B',
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                    whiteSpace: 'nowrap',
                  }}
                >
                  {r.pairShort}
                </div>
                <div
                  style={{ color: '#8E877B', textAlign: 'right', fontVariantNumeric: 'tabular-nums' }}
                >
                  {r.bytesLabel}
                </div>
              </Hov>
            ))}
          </div>

          <div
            style={{
              padding: '11px 18px',
              borderTop: '1px solid #2C2A26',
              display: 'flex',
              gap: '16px',
              flexWrap: 'wrap',
            }}
          >
            {v.legend.map((l) => (
              <div
                key={l.t}
                style={{ display: 'flex', alignItems: 'center', gap: '6px', fontSize: '11px', color: '#8E877B' }}
              >
                <span style={{ width: '6px', height: '6px', borderRadius: '50%', background: l.c }} />
                {l.t}
              </div>
            ))}
          </div>
        </div>

        <div
          style={{
            display: 'flex',
            flexDirection: 'column',
            gap: '16px',
            flex: '1 1 330px',
            maxWidth: '400px',
            minWidth: 0,
            height: 'calc(100vh - 88px)',
            minHeight: '520px',
          }}
        >
          <div
            style={{
              background: '#171614',
              border: `1px solid ${v.chainCardLine}`,
              borderRadius: '4px',
              padding: '16px 18px 18px',
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
              <div style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.14em', color: '#8E877B' }}>
                CHAIN STATUS
              </div>
              <div style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
                <div
                  style={{ width: '7px', height: '7px', borderRadius: '50%', background: v.chainPipDark }}
                />
                <span style={{ fontSize: '11.5px', fontWeight: 500, color: v.chainPipDark }}>
                  {v.chainPipLabel}
                </span>
              </div>
            </div>

            <div style={{ display: 'flex', alignItems: 'baseline', gap: '8px', marginTop: '14px' }}>
              <span
                style={{
                  fontFamily: MONO,
                  fontSize: '30px',
                  color: '#EDE7DB',
                  fontVariantNumeric: 'tabular-nums',
                }}
              >
                {v.chainLen}
              </span>
              <span style={{ fontSize: '12px', color: '#8E877B' }}>records in history</span>
            </div>

            <div
              style={{
                fontFamily: MONO,
                fontSize: '10px',
                letterSpacing: '.12em',
                color: '#6E6960',
                marginTop: '16px',
              }}
            >
              HEAD FINGERPRINT
            </div>
            <div
              style={{
                fontFamily: MONO,
                fontSize: '11.5px',
                color: '#B9B2A5',
                lineHeight: 1.7,
                marginTop: '6px',
                wordBreak: 'break-all',
              }}
            >
              {v.headGrouped}
            </div>

            <div style={{ display: 'flex', gap: '2px', marginTop: '12px', height: '22px' }}>
              {v.fingerprint.map((b, i) => (
                <div key={i} style={{ flex: 1, borderRadius: '1px', background: b.c }} />
              ))}
            </div>

            <div style={{ fontSize: '11.5px', color: '#8E877B', marginTop: '12px' }}>
              Two devices holding {v.chainLen} records must show this exact fingerprint. If one differs, the
              board has rewritten history and every device notices at once.
            </div>
          </div>

          <div
            style={{
              background: '#FFFDF9',
              border: '1px solid #D9D2C5',
              borderRadius: '4px',
              display: 'flex',
              flexDirection: 'column',
              flex: 1,
              minHeight: 0,
              overflow: 'hidden',
            }}
          >
            <div style={{ padding: '14px 16px 12px', borderBottom: '1px solid #EDE7DB' }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: '7px' }}>
                <div style={{ width: '5px', height: '5px', borderRadius: '50%', background: '#A44A2E' }} />
                <div style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.14em', color: '#8B8375' }}>
                  DEVICE LOG · PRIVATE
                </div>
              </div>
              <div style={{ fontSize: '12px', color: '#6B6459', marginTop: '7px' }}>
                What this device is doing locally. None of it is posted, and no other device can see it.
              </div>
            </div>
            <div style={{ flex: 1, overflowY: 'auto', padding: '4px 0' }}>
              {v.eventRows.map((e) => (
                <div
                  key={e.key}
                  style={{
                    display: 'flex',
                    gap: '10px',
                    padding: '5px 16px',
                    fontFamily: MONO,
                    fontSize: '11px',
                    lineHeight: 1.45,
                  }}
                >
                  <span style={{ color: '#B0A796', flex: '0 0 auto', fontVariantNumeric: 'tabular-nums' }}>
                    {e.t}
                  </span>
                  <span style={{ color: e.fg }}>{e.text}</span>
                </div>
              ))}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
