import { HATCH, HATCH_45, MONO, PHOTO_ASPECT, SERIF, type Vals } from '../derive';

/**
 * Both of you said yes, and how long the cryptography took to say so.
 *
 * Two numbers, deliberately not interchangeable. `protocol_us` is the hero: the
 * second decision landing on the board to the answer being known. `total_us`
 * starts at this user's own tap and therefore contains a person thinking, which
 * is why the split bar exists -- without it the honest small number would be
 * read as the large one.
 */
export default function Matches({ v }: { v: Vals }) {
  return (
    <div style={{ padding: '34px 36px 60px', maxWidth: '880px', margin: '0 auto' }}>
      <div style={{ borderBottom: '1px solid #DED7CA', paddingBottom: '18px' }}>
        <div style={{ fontFamily: MONO, fontSize: '10.5px', letterSpacing: '.16em', color: '#8B8375' }}>
          MATCHES
        </div>
        <div style={{ fontFamily: SERIF, fontSize: '34px', lineHeight: 1.1, marginTop: '8px' }}>
          Both of you said yes
        </div>
      </div>

      {v.noMatches && (
        <div
          style={{
            marginTop: '28px',
            border: '1px dashed #D2CABA',
            borderRadius: '4px',
            padding: '34px',
            textAlign: 'center',
            color: '#8B8375',
            fontSize: '13.5px',
          }}
        >
          Nothing here yet. A match appears only after all three committee shares arrive. Never before.
        </div>
      )}

      <div style={{ display: 'flex', flexDirection: 'column', gap: '16px', marginTop: '22px' }}>
        {v.matches.map((m) => (
          <div
            key={m.user_id}
            style={{
              background: '#FFFDF9',
              border: '1px solid #E1DACD',
              borderRadius: '4px',
              overflow: 'hidden',
            }}
          >
            <div style={{ display: 'flex', flexWrap: 'wrap' }}>
              <div style={{ padding: '24px', flex: '1 1 320px', minWidth: 0 }}>
                <div style={{ display: 'flex', gap: '14px', alignItems: 'flex-start' }}>
                  <div
                    style={{
                      width: '60px',
                      height: '60px',
                      flex: '0 0 60px',
                      borderRadius: '50%',
                      border: '1px solid #E1DACD',
                      overflow: 'hidden',
                      position: 'relative',
                      background: HATCH_45,
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'center',
                      fontFamily: MONO,
                      fontSize: '18px',
                      color: '#A79E8E',
                    }}
                  >
                    {m.noAvatar && <span>{m.initial}</span>}
                    {m.hasAvatar && (
                      <img
                        src={m.avatarUrl}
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
                  <div>
                    <div style={{ fontFamily: SERIF, fontSize: '28px', lineHeight: 1.15 }}>
                      {m.display_name}
                    </div>
                    <div style={{ fontFamily: MONO, fontSize: '12px', color: '#8B8375', marginTop: '2px' }}>
                      {m.ageLabel}
                    </div>
                  </div>
                </div>
                <div style={{ fontSize: '14px', color: '#5C5548', marginTop: '14px' }}>{m.bioLabel}</div>

                {m.hasPhotos && (
                  <div style={{ display: 'flex', gap: '7px', marginTop: '14px' }}>
                    {m.photos.map((ph) => (
                      <div
                        key={ph.key}
                        style={{
                          flex: 1,
                          minWidth: 0,
                          maxWidth: '96px',
                          aspectRatio: PHOTO_ASPECT,
                          borderRadius: '3px',
                          border: '1px solid #E1DACD',
                          overflow: 'hidden',
                          position: 'relative',
                          background: HATCH,
                          display: 'flex',
                          alignItems: 'flex-end',
                          padding: '7px',
                        }}
                      >
                        {ph.none && (
                          <span
                            style={{
                              fontFamily: MONO,
                              fontSize: '8.5px',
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

                {m.hasPrompts && (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: '11px', marginTop: '16px' }}>
                    {m.prompts.map((pr) => (
                      <div key={pr.key} style={{ borderLeft: '2px solid #E1DACD', paddingLeft: '12px' }}>
                        <div
                          style={{
                            fontFamily: MONO,
                            fontSize: '9.5px',
                            letterSpacing: '.1em',
                            color: '#A79E8E',
                          }}
                        >
                          {pr.q}
                        </div>
                        <div
                          style={{
                            fontFamily: SERIF,
                            fontSize: '17px',
                            lineHeight: 1.38,
                            color: '#3E3930',
                            marginTop: '4px',
                          }}
                        >
                          {pr.a}
                        </div>
                      </div>
                    ))}
                  </div>
                )}

                <div
                  style={{
                    fontFamily: MONO,
                    fontSize: '11px',
                    color: '#A79E8E',
                    marginTop: '16px',
                    wordBreak: 'break-all',
                  }}
                >
                  pair {m.pairShort}
                </div>
              </div>

              <div
                style={{
                  background: '#F7F3EA',
                  borderLeft: '1px solid #E7E1D4',
                  padding: '22px 24px 20px',
                  flex: '1 1 340px',
                  minWidth: 0,
                }}
              >
                <div style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.14em', color: '#8B8375' }}>
                  PROTOCOL TIME
                </div>

                {m.dirty && (
                  <div
                    style={{
                      marginTop: '6px',
                      border: '1px solid #B3251C',
                      borderRadius: '3px',
                      padding: '9px 10px',
                      background: 'rgba(179,37,28,.06)',
                    }}
                  >
                    <div style={{ fontSize: '12px', color: '#8E1B14', fontWeight: 500 }}>
                      Measurement interrupted
                    </div>
                    <div style={{ fontSize: '11.5px', color: '#8E1B14', marginTop: '3px' }}>
                      The connection dropped {m.reconnects}× mid-run. This number is not trustworthy.
                    </div>
                  </div>
                )}

                <div style={{ display: 'flex', alignItems: 'baseline', gap: '6px', marginTop: '8px' }}>
                  <span
                    style={{
                      fontFamily: MONO,
                      fontSize: '52px',
                      fontWeight: 500,
                      letterSpacing: '-.02em',
                      fontVariantNumeric: 'tabular-nums',
                      color: m.heroFg,
                    }}
                  >
                    {m.protoNum}
                  </span>
                  <span style={{ fontFamily: MONO, fontSize: '18px', color: '#8B8375' }}>ms</span>
                </div>
                <div style={{ fontSize: '12px', color: '#6B6459', marginTop: '4px', maxWidth: '280px' }}>
                  {m.measured
                    ? 'From the second decision landing on the board to the answer being known.'
                    : 'This device was not running when the pair resolved, so it has no measurement of it. The match is on the board either way; the number is not.'}
                </div>

                {m.measured && (
                <div style={{ marginTop: '18px' }}>
                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      fontSize: '11.5px',
                      color: '#8B8375',
                    }}
                  >
                    <span>total, from your tap</span>
                    <span style={{ fontFamily: MONO, color: '#5C5548' }}>{m.totalLabel}</span>
                  </div>
                  <div
                    style={{
                      display: 'flex',
                      height: '8px',
                      marginTop: '6px',
                      borderRadius: '2px',
                      overflow: 'hidden',
                      background: '#E7E1D4',
                    }}
                  >
                    <div style={{ background: '#CFC6B4', width: m.waitPct }} />
                    <div style={{ background: v.accent, width: m.protoPct }} />
                  </div>
                  <div
                    style={{
                      display: 'flex',
                      gap: '14px',
                      marginTop: '7px',
                      fontSize: '11px',
                      color: '#8B8375',
                      flexWrap: 'wrap',
                    }}
                  >
                    <span style={{ display: 'flex', alignItems: 'center', gap: '5px' }}>
                      <span
                        style={{ width: '8px', height: '8px', background: '#CFC6B4', borderRadius: '1px' }}
                      />
                      waiting for them to decide
                    </span>
                    <span style={{ display: 'flex', alignItems: 'center', gap: '5px' }}>
                      <span
                        style={{ width: '8px', height: '8px', borderRadius: '1px', background: v.accent }}
                      />
                      protocol
                    </span>
                  </div>
                  <div style={{ fontSize: '11.5px', color: '#8B8375', marginTop: '8px' }}>
                    Almost all of the total is {m.waitLabel} of a person thinking. The cryptography is the
                    small part.
                  </div>
                </div>
                )}

                {m.measured && (
                <div
                  onClick={m.toggle}
                  style={{
                    marginTop: '18px',
                    fontFamily: MONO,
                    fontSize: '11px',
                    letterSpacing: '.08em',
                    color: '#6B6459',
                    cursor: 'pointer',
                    borderTop: '1px solid #E7E1D4',
                    paddingTop: '12px',
                  }}
                >
                  {m.toggleLabel}
                </div>
                )}

                {m.measured && m.open && (
                  <div
                    style={{
                      display: 'grid',
                      gridTemplateColumns: '1fr 1fr',
                      gap: '10px 16px',
                      marginTop: '12px',
                    }}
                  >
                    {m.breakdown.map((b) => (
                      <div key={b.k}>
                        <div
                          style={{
                            fontFamily: MONO,
                            fontSize: '10px',
                            letterSpacing: '.1em',
                            color: '#A79E8E',
                          }}
                        >
                          {b.k}
                        </div>
                        <div
                          style={{ fontFamily: MONO, fontSize: '14px', color: '#3E3930', marginTop: '2px' }}
                        >
                          {b.v}
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
