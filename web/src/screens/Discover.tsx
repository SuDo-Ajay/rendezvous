import { HATCH, HATCH_45, MONO, PHOTO_ASPECT, SERIF, type Vals } from '../derive';
import { Hov } from '../ui';

/**
 * One person at a time, and the one irreversible control in the app.
 *
 * Like and pass are the same button twice: same size, same border, same hover,
 * same position, same path through the engine. That symmetry is not politeness
 * -- both post identical traffic, and a control that made one look heavier than
 * the other would hand an observer the answer the protocol spends its whole
 * budget hiding.
 *
 * The draw lives in the rail now. What stays here is one line saying why the
 * buttons are inert when they are, which is a different job from explaining the
 * draw and should not be the same paragraph.
 */
export default function Discover({ v }: { v: Vals }) {
  return (
    <div style={{ padding: '34px 36px 60px', maxWidth: '660px', margin: '0 auto' }}>
      <div
        style={{
          display: 'flex',
          alignItems: 'flex-end',
          justifyContent: 'space-between',
          gap: '20px',
          borderBottom: '1px solid #DED7CA',
          paddingBottom: '16px',
        }}
      >
        <div>
          <div style={{ fontFamily: MONO, fontSize: '10.5px', letterSpacing: '.16em', color: '#8B8375' }}>
            DISCOVER
          </div>
          <div style={{ fontFamily: SERIF, fontSize: '32px', lineHeight: 1.1, marginTop: '8px' }}>
            One at a time
          </div>
        </div>
        {!v.noPeople && (
          <div style={{ fontFamily: MONO, fontSize: '11px', color: '#8B8375', paddingBottom: '6px' }}>
            {v.remainingLabel}
          </div>
        )}
      </div>

      {/* Running out is what a small board does, so this reads as an ordinary
          end rather than as something missing. */}
      {v.noPeople && (
        <div
          style={{
            marginTop: '22px',
            border: '1px dashed #D2CABA',
            borderRadius: '4px',
            padding: '44px 34px',
            textAlign: 'center',
          }}
        >
          <div style={{ fontFamily: SERIF, fontSize: '22px', color: '#3E3930' }}>That's everyone.</div>
          <div
            style={{
              color: '#8B8375',
              fontSize: '13px',
              marginTop: '8px',
              maxWidth: '380px',
              marginLeft: 'auto',
              marginRight: 'auto',
            }}
          >
            {v.noPeopleLabel}
          </div>
        </div>
      )}

      <div style={{ marginTop: '20px' }}>
        {v.people.map((p) => (
          <div
            key={p.user_id}
            style={{
              background: '#FFFDF9',
              border: '1px solid #E1DACD',
              borderRadius: '4px',
              padding: '26px 26px 22px',
              display: 'flex',
              flexDirection: 'column',
            }}
          >
            <div style={{ display: 'flex', gap: '15px', alignItems: 'flex-start' }}>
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
                  fontSize: '19px',
                  color: '#A79E8E',
                }}
              >
                {p.noAvatar && <span>{p.initial}</span>}
                {p.hasAvatar && (
                  <img
                    src={p.avatarUrl}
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
                <div style={{ display: 'flex', alignItems: 'baseline', gap: '9px', flexWrap: 'wrap' }}>
                  <span style={{ fontFamily: SERIF, fontSize: '30px', lineHeight: 1.15 }}>
                    {p.display_name}
                  </span>
                  <span style={{ fontFamily: MONO, fontSize: '13px', color: '#8B8375' }}>{p.ageLabel}</span>
                </div>
                <div
                  style={{
                    display: 'inline-flex',
                    alignItems: 'center',
                    gap: '6px',
                    marginTop: '7px',
                    padding: '2px 7px',
                    borderRadius: '2px',
                    border: `1px solid ${p.chipLine}`,
                    background: p.chipBg,
                    color: p.chipFg,
                    fontFamily: MONO,
                    fontSize: '10px',
                    letterSpacing: '.1em',
                  }}
                >
                  {p.chipLabel}
                </div>
              </div>
            </div>

            <div style={{ fontSize: '14.5px', color: '#5C5548', marginTop: '15px' }}>{p.bioLabel}</div>

            {p.hasPhotos && (
              <div
                style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(auto-fill,minmax(122px,1fr))',
                  gap: '8px',
                  marginTop: '16px',
                }}
              >
                {p.photos.map((ph) => (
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
                        style={{ fontFamily: MONO, fontSize: '9px', letterSpacing: '.08em', color: '#A79E8E' }}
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

            {p.hasPrompts && (
              <div style={{ display: 'flex', flexDirection: 'column', gap: '15px', marginTop: '20px' }}>
                {p.prompts.map((pr) => (
                  <div key={pr.key} style={{ borderLeft: '2px solid #E1DACD', paddingLeft: '13px' }}>
                    <div
                      style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.1em', color: '#A79E8E' }}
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

            <div style={{ borderTop: '1px solid #EDE7DB', marginTop: '22px', paddingTop: '18px' }}>
              {p.showTap && (
                <div>
                  <div
                    style={{
                      fontFamily: MONO,
                      fontSize: '10px',
                      letterSpacing: '.1em',
                      color: '#9A917F',
                      marginBottom: '9px',
                    }}
                  >
                    FINAL — A DECISION CANNOT BE CHANGED
                  </div>
                  <div style={{ display: 'flex', gap: '10px' }}>
                    <Hov
                      onClick={p.askPass}
                      style={{
                        flex: 1,
                        height: '44px',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        border: '1px solid #221F1B',
                        borderRadius: '3px',
                        cursor: 'pointer',
                        fontSize: '14px',
                        fontWeight: 500,
                        background: '#FFFDF9',
                      }}
                      hover={{ background: '#221F1B', color: '#FFFDF9' }}
                    >
                      Pass
                    </Hov>
                    <Hov
                      onClick={p.askLike}
                      style={{
                        flex: 1,
                        height: '44px',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        border: '1px solid #221F1B',
                        borderRadius: '3px',
                        cursor: 'pointer',
                        fontSize: '14px',
                        fontWeight: 500,
                        background: '#FFFDF9',
                      }}
                      hover={{ background: '#221F1B', color: '#FFFDF9' }}
                    >
                      Like
                    </Hov>
                  </div>
                </div>
              )}

              {p.showHold && (
                <div>
                  <div
                    style={{
                      fontFamily: MONO,
                      fontSize: '10px',
                      letterSpacing: '.1em',
                      color: '#9A917F',
                      marginBottom: '9px',
                    }}
                  >
                    FINAL — HOLD TO SEND
                  </div>
                  <div style={{ display: 'flex', gap: '10px' }}>
                    <div
                      onPointerDown={p.holdPass}
                      onPointerUp={v.holdEnd}
                      onPointerLeave={v.holdEnd}
                      style={{
                        flex: 1,
                        height: '44px',
                        position: 'relative',
                        overflow: 'hidden',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        border: '1px solid #221F1B',
                        borderRadius: '3px',
                        cursor: 'pointer',
                        fontSize: '14px',
                        fontWeight: 500,
                        background: '#FFFDF9',
                        userSelect: 'none',
                      }}
                    >
                      <div
                        style={{
                          position: 'absolute',
                          left: 0,
                          top: 0,
                          bottom: 0,
                          background: '#E7E1D4',
                          transition: 'width 640ms linear',
                          width: p.passFill,
                        }}
                      />
                      <span style={{ position: 'relative' }}>Hold to pass</span>
                    </div>
                    <div
                      onPointerDown={p.holdLike}
                      onPointerUp={v.holdEnd}
                      onPointerLeave={v.holdEnd}
                      style={{
                        flex: 1,
                        height: '44px',
                        position: 'relative',
                        overflow: 'hidden',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        border: '1px solid #221F1B',
                        borderRadius: '3px',
                        cursor: 'pointer',
                        fontSize: '14px',
                        fontWeight: 500,
                        background: '#FFFDF9',
                        userSelect: 'none',
                      }}
                    >
                      <div
                        style={{
                          position: 'absolute',
                          left: 0,
                          top: 0,
                          bottom: 0,
                          background: '#E7E1D4',
                          transition: 'width 640ms linear',
                          width: p.likeFill,
                        }}
                      />
                      <span style={{ position: 'relative' }}>Hold to like</span>
                    </div>
                  </div>
                </div>
              )}

              {p.showConfirm && (
                <div
                  style={{
                    border: '1px solid #221F1B',
                    borderRadius: '3px',
                    padding: '13px 13px 12px',
                    background: '#F7F3EA',
                  }}
                >
                  <div style={{ fontSize: '13.5px', lineHeight: 1.45 }}>
                    Send <b>{p.confirmWord}</b> for {p.display_name}. This is written to the board once and
                    cannot be withdrawn or changed.
                  </div>
                  <div style={{ display: 'flex', gap: '10px', marginTop: '12px' }}>
                    <Hov
                      onClick={p.cancel}
                      style={{
                        flex: 1,
                        height: '40px',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        border: '1px solid #C6BDAC',
                        borderRadius: '3px',
                        cursor: 'pointer',
                        fontSize: '13.5px',
                        background: 'transparent',
                      }}
                      hover={{ borderColor: '#221F1B' }}
                    >
                      Cancel
                    </Hov>
                    <Hov
                      onClick={p.commit}
                      style={{
                        flex: 1,
                        height: '40px',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        border: '1px solid #221F1B',
                        background: '#221F1B',
                        color: '#FFFDF9',
                        borderRadius: '3px',
                        cursor: 'pointer',
                        fontSize: '13.5px',
                        fontWeight: 500,
                      }}
                      hover={{ background: '#3A342C' }}
                    >
                      Confirm
                    </Hov>
                  </div>
                </div>
              )}

              {p.isSubmitted && (
                <div>
                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: '10px',
                    }}
                  >
                    <span style={{ fontSize: '13.5px', color: '#3E3930' }}>{p.phaseLabel}</span>
                    <span style={{ display: 'flex', gap: '4px' }}>
                      {p.shareDots.map((d, i) => (
                        <span
                          key={i}
                          style={{ width: '7px', height: '7px', borderRadius: '50%', background: d.bg }}
                        />
                      ))}
                    </span>
                  </div>
                  <div style={{ fontSize: '12px', color: '#8B8375', marginTop: '7px' }}>{p.phaseSub}</div>
                </div>
              )}

              {p.isMatched && (
                <div
                  onClick={v.goMatches}
                  style={{
                    cursor: 'pointer',
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: '12px',
                  }}
                >
                  <div>
                    <div style={{ fontFamily: SERIF, fontSize: '22px', color: v.accent }}>Mutual match</div>
                    <div style={{ fontSize: '12.5px', color: '#8B8375', marginTop: '3px' }}>
                      resolved in {p.protoLabel}
                    </div>
                  </div>
                  <div style={{ fontFamily: MONO, fontSize: '11px', color: v.accent, letterSpacing: '.08em' }}>
                    VIEW →
                  </div>
                </div>
              )}

              {p.isNoMatch && (
                <div>
                  <div style={{ fontSize: '16px', color: '#3E3930' }}>No match</div>
                  <div style={{ fontSize: '12.5px', color: '#8B8375', marginTop: '4px' }}>
                    Only a mutual yes is ever revealed. Nothing else about either answer was computed, sent,
                    or stored.
                  </div>
                </div>
              )}

              {/* Both controls, drawn in outline. The shape of the decision is
                  still there, and neither of them is offered as a thing that
                  would work if only you tried. */}
              {p.showClosed && (
                <div>
                  <div style={{ display: 'flex', gap: '10px' }}>
                    <div
                      style={{
                        flex: 1,
                        height: '46px',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        border: '1px dashed #D2CABA',
                        borderRadius: '3px',
                        fontSize: '14.5px',
                        color: '#B0A796',
                        background: 'transparent',
                      }}
                    >
                      Pass
                    </div>
                    <div
                      style={{
                        flex: 1,
                        height: '46px',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        border: '1px dashed #D2CABA',
                        borderRadius: '3px',
                        fontSize: '14.5px',
                        color: '#B0A796',
                        background: 'transparent',
                      }}
                    >
                      Like
                    </div>
                  </div>
                  <div style={{ fontSize: '12.5px', color: '#8B8375', marginTop: '10px' }}>
                    {v.drawCardLine}
                  </div>
                </div>
              )}

              {p.isUnreachable && (
                <div>
                  <div style={{ fontSize: '14px', color: '#8B8375' }}>Hasn't published keys yet</div>
                  <div style={{ fontSize: '12.5px', color: '#A79E8E', marginTop: '4px' }}>
                    A profile exists, but there is nothing to encrypt a decision to.
                  </div>
                </div>
              )}
            </div>

            {v.showNext && (
              <Hov
                onClick={v.nextPerson}
                style={{
                  height: '44px',
                  marginTop: '16px',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'center',
                  border: '1px solid #C6BDAC',
                  borderRadius: '3px',
                  cursor: 'pointer',
                  fontSize: '14px',
                }}
                hover={{ borderColor: '#221F1B', background: '#F7F3EA' }}
              >
                {v.nextLabel}
              </Hov>
            )}
          </div>
        ))}
      </div>
    </div>
  );
}
