import { useRef } from 'react';
import { HATCH_FINE, MONO, PHOTO_ASPECT, SANS, SERIF, type Vals } from '../derive';
import { Hov } from '../ui';

/**
 * The profile editor, and the prompt picker that lives inside it.
 *
 * Every limit here is the engine's, enforced by what the form will let you do
 * rather than by an error afterwards: the sixth photo is the last tile offered,
 * the third prompt is the last slot, a question already answered is not in the
 * list, and the counters run in bytes because that is what gets checked. A post
 * refused after somebody has written three answers loses the answers.
 *
 * The megabyte is the exception, and deliberately so. It is drawn as a budget
 * being spent rather than a limit being approached, and a photo that would
 * overflow it is re-encoded smaller instead of turned away.
 *
 * No control here removes anything from the board, so none of them says it
 * does. "Leave out" and "Swap out" describe what actually happens: the next
 * version does not mention it, and the version that did is still up there.
 */
export default function EditProfile({ v }: { v: Vals }) {
  const fileInput = useRef<HTMLInputElement>(null);
  return (
    <div
      onClick={v.closeEdit}
      style={{
        position: 'fixed',
        inset: 0,
        zIndex: 40,
        background: 'rgba(34,31,27,.34)',
        display: 'flex',
        alignItems: 'flex-start',
        justifyContent: 'center',
        padding: '40px 20px',
        overflow: 'auto',
        animation: 'noticeIn 180ms ease-out',
      }}
    >
      {/* The backdrop closes; the card must not, or every keystroke inside it
          would dismiss the thing being typed into. */}
      <div
        onClick={(e) => e.stopPropagation()}
        style={{
          width: '560px',
          maxWidth: '100%',
          margin: 'auto 0',
          maxHeight: 'calc(100vh - 80px)',
          background: '#F5F2EC',
          border: '1px solid #D9D2C5',
          borderRadius: '5px',
          boxShadow: '0 26px 70px rgba(34,31,27,.28)',
          display: 'flex',
          flexDirection: 'column',
          overflow: 'hidden',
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
            EDIT PROFILE
          </div>
          <div style={{ fontFamily: SERIF, fontSize: '26px', lineHeight: 1.15, marginTop: '7px' }}>
            Change anything, any time.
          </div>
        </div>
        <Hov
          onClick={v.closeEdit}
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
        {v.pickOpen && (
          <div>
            <div
              style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '12px' }}
            >
              <div style={{ fontFamily: SERIF, fontSize: '22px' }}>Pick a prompt</div>
              <Hov
                onClick={v.closePick}
                style={{
                  fontSize: '12.5px',
                  color: '#6B6459',
                  cursor: 'pointer',
                  borderBottom: '1px solid #C6BDAC',
                }}
                hover={{ color: '#221F1B' }}
              >
                Back
              </Hov>
            </div>
            <div style={{ fontSize: '12.5px', color: '#8B8375', marginTop: '6px' }}>
              The questions are a fixed set — a post carries the prompt's number, so one that isn't on this
              list cannot be published at all.
            </div>
            <div style={{ display: 'flex', gap: '6px', flexWrap: 'wrap', marginTop: '14px' }}>
              {v.pickCats.map((c) => (
                <div
                  key={c.key}
                  onClick={c.go}
                  style={{
                    padding: '6px 11px',
                    borderRadius: '2px',
                    cursor: 'pointer',
                    fontSize: '12px',
                    border: `1px solid ${c.line}`,
                    background: c.bg,
                    color: c.fg,
                  }}
                >
                  {c.label}
                </div>
              ))}
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: '7px', marginTop: '14px' }}>
              {v.pickList.map((q) => (
                <Hov
                  key={q.key}
                  onClick={q.go}
                  style={{
                    border: '1px solid #E1DACD',
                    background: '#FFFDF9',
                    borderRadius: '3px',
                    padding: '13px 15px',
                    cursor: 'pointer',
                    fontFamily: SERIF,
                    fontSize: '17px',
                    color: '#3E3930',
                  }}
                  hover={{ borderColor: '#221F1B', background: '#FBF8F1' }}
                >
                  {q.text}
                </Hov>
              ))}
            </div>
            {v.pickEmpty && (
              <div
                style={{
                  border: '1px dashed #D2CABA',
                  borderRadius: '3px',
                  padding: '20px',
                  textAlign: 'center',
                  fontSize: '12.5px',
                  color: '#A79E8E',
                  marginTop: '14px',
                }}
              >
                You have used every prompt in this category.
              </div>
            )}
          </div>
        )}

        {v.editFormOpen && (
          <div>
            <div
              style={{
                background: '#FFFDF9',
                border: '1px solid #E1DACD',
                borderRadius: '4px',
                padding: '18px 19px',
                display: 'flex',
                flexDirection: 'column',
                gap: '16px',
              }}
            >
              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                  <span
                    style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.12em', color: '#8B8375' }}
                  >
                    DISPLAY NAME
                  </span>
                  <span style={{ fontFamily: MONO, fontSize: '10px', color: '#A79E8E' }}>{v.eNameCount}</span>
                </div>
                <input
                  value={v.eName}
                  onChange={(e) => v.onEName(e.target.value)}
                  style={{
                    width: '100%',
                    marginTop: '7px',
                    padding: '10px 12px',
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
                  <span
                    style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.12em', color: '#8B8375' }}
                  >
                    BIO
                  </span>
                  <span style={{ fontFamily: MONO, fontSize: '10px', color: '#A79E8E' }}>{v.eBioCount}</span>
                </div>
                <textarea
                  value={v.eBio}
                  onChange={(e) => v.onEBio(e.target.value)}
                  rows={3}
                  style={{
                    width: '100%',
                    marginTop: '7px',
                    padding: '10px 12px',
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

              {/* Not a field. The date it comes from was asked once at
                  sign-up and is not offered again -- a rule this interface
                  keeps, not one the board enforces. */}
              <div style={{ display: 'flex', gap: '12px' }}>
                <div style={{ flex: 1 }}>
                  <div
                    style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.12em', color: '#8B8375' }}
                  >
                    AGE
                  </div>
                  <div
                    style={{
                      marginTop: '7px',
                      padding: '10px 12px',
                      border: '1px solid #EDE7DB',
                      borderRadius: '3px',
                      background: 'transparent',
                      fontFamily: MONO,
                      fontSize: '12px',
                      color: '#A79E8E',
                    }}
                  >
                    {v.eAgeLabel}
                  </div>
                </div>
              </div>
            </div>

            <div
              style={{
                display: 'flex',
                alignItems: 'baseline',
                justifyContent: 'space-between',
                marginTop: '20px',
              }}
            >
              <div style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.14em', color: '#8B8375' }}>
                PHOTOS
              </div>
              <div style={{ fontFamily: MONO, fontSize: '10.5px', color: '#A79E8E' }}>{v.ePhotoCount}</div>
            </div>
            {/* A budget being spent, shown the way a form shows characters
                remaining. Never red, never an error: filling it is what it is
                for, and somebody adding a sixth photo has done nothing wrong. */}
            <div
              style={{
                background: '#FFFDF9',
                border: '1px solid #E1DACD',
                borderRadius: '3px',
                padding: '12px 13px',
                marginTop: '9px',
              }}
            >
              <div
                style={{
                  display: 'flex',
                  alignItems: 'baseline',
                  justifyContent: 'space-between',
                  gap: '10px',
                }}
              >
                <span style={{ fontSize: '12.5px', color: '#3E3930' }}>{v.spentLabel} of 1 MB used</span>
                <span style={{ fontFamily: MONO, fontSize: '11px', color: '#8B8375' }}>
                  {v.leftLabel} left
                </span>
              </div>
              <div
                style={{
                  display: 'flex',
                  gap: '2px',
                  height: '7px',
                  marginTop: '8px',
                  borderRadius: '2px',
                  overflow: 'hidden',
                  background: '#EDE7DB',
                }}
              >
                {v.budgetBar.map((b) => (
                  <div key={b.key} style={{ height: '7px', background: b.bg, width: b.w }} />
                ))}
              </div>
              <div style={{ fontSize: '11.5px', color: '#8B8375', marginTop: '8px' }}>{v.budgetNote}</div>
            </div>

            <div
              style={{
                display: 'grid',
                gridTemplateColumns: 'repeat(3,1fr)',
                gap: '8px',
                marginTop: '9px',
              }}
            >
              {v.ePhotos.map((ph) => (
                <div
                  key={ph.key}
                  style={{
                    border: '1px solid #E1DACD',
                    borderRadius: '3px',
                    overflow: 'hidden',
                    background: '#FFFDF9',
                  }}
                >
                  <div
                    style={{
                      aspectRatio: PHOTO_ASPECT,
                      position: 'relative',
                      overflow: 'hidden',
                      background: HATCH_FINE,
                    }}
                  >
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
                    <div
                      style={{
                        position: 'absolute',
                        left: 0,
                        right: 0,
                        top: 0,
                        display: 'flex',
                        justifyContent: 'space-between',
                        gap: '4px',
                        padding: '5px',
                      }}
                    >
                      <Hov
                        onClick={ph.up}
                        style={{
                          width: '22px',
                          height: '22px',
                          borderRadius: '2px',
                          background: 'rgba(255,253,249,.9)',
                          border: '1px solid #D9D2C5',
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'center',
                          cursor: 'pointer',
                          fontSize: '10px',
                          color: '#3E3930',
                        }}
                        hover={{ background: '#FFFDF9', borderColor: '#221F1B' }}
                      >
                        ←
                      </Hov>
                      <Hov
                        onClick={ph.down}
                        style={{
                          width: '22px',
                          height: '22px',
                          borderRadius: '2px',
                          background: 'rgba(255,253,249,.9)',
                          border: '1px solid #D9D2C5',
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'center',
                          cursor: 'pointer',
                          fontSize: '10px',
                          color: '#3E3930',
                        }}
                        hover={{ background: '#FFFDF9', borderColor: '#221F1B' }}
                      >
                        →
                      </Hov>
                    </div>
                  </div>
                  <div style={{ padding: '7px 8px 8px' }}>
                    <div
                      style={{ fontFamily: MONO, fontSize: '8.5px', letterSpacing: '.08em', color: '#A79E8E' }}
                    >
                      {ph.n}
                    </div>
                    <div
                      style={{
                        display: 'flex',
                        alignItems: 'baseline',
                        justifyContent: 'space-between',
                        gap: '6px',
                        marginTop: '4px',
                      }}
                    >
                      <span style={{ fontFamily: MONO, fontSize: '11px', color: '#5C5548' }}>{ph.size}</span>
                      <Hov
                        onClick={ph.drop}
                        style={{
                          fontSize: '11px',
                          color: '#8B8375',
                          cursor: 'pointer',
                          borderBottom: '1px solid #D9D2C5',
                        }}
                        hover={{ color: '#221F1B' }}
                      >
                        Leave out
                      </Hov>
                    </div>
                    {ph.degraded && (
                      <div
                        style={{ fontSize: '10.5px', color: '#8B8375', marginTop: '4px', lineHeight: 1.3 }}
                      >
                        {ph.degradedLabel}
                      </div>
                    )}
                  </div>
                </div>
              ))}
            </div>

            {v.canAddPhoto && (
              <>
                {/* The one piece of DOM plumbing on this screen. A file input
                    cannot be opened from anywhere but a click on itself, so the
                    dashed box reaches it through this ref. Both live under the
                    same condition, so past the ceiling there is no picker here
                    at all rather than a hidden one. */}
                <input
                  ref={fileInput}
                  type="file"
                  accept="image/*"
                  onChange={(e) => {
                    const f = e.target.files?.[0] ?? null;
                    // Cleared so the same file can be chosen twice -- otherwise
                    // the second attempt fires no change event at all and the
                    // button looks broken.
                    e.target.value = '';
                    v.chooseFile(f);
                  }}
                  style={{ display: 'none' }}
                />
                <Hov
                  onClick={() => fileInput.current?.click()}
                  onDrop={(e) => {
                    e.preventDefault();
                    v.chooseFile(e.dataTransfer?.files?.[0] ?? null);
                  }}
                  onDragOver={(e) => {
                    e.preventDefault();
                    v.onDragOver();
                  }}
                  onDragLeave={v.onDragLeave}
                  style={{
                    marginTop: '9px',
                    border: `1px dashed ${v.dropLine}`,
                    background: v.dropBg,
                    borderRadius: '3px',
                    padding: '18px 14px',
                    textAlign: 'center',
                    cursor: 'pointer',
                  }}
                  hover={{ borderColor: '#221F1B' }}
                >
                  <div style={{ fontSize: '13.5px', color: '#3E3930' }}>Choose a photo, or drop one here</div>
                  <div style={{ fontSize: '11.5px', color: '#8B8375', marginTop: '5px' }}>
                    Cropped to 4:5, resized and re-encoded on this device. The original never leaves it.
                  </div>
                </Hov>
              </>
            )}
            {v.photoBusy && !v.cropOpen && (
              <div style={{ marginTop: '8px', fontSize: '12px', color: '#8B8375' }}>Reading the file…</div>
            )}
            {/* While the cropper is open it shows this itself, next to the
                Cancel that answers it. */}
            {v.hasPhotoMsg && !v.cropOpen && (
              <div style={{ marginTop: '9px', fontSize: '12px', color: '#8B8375', lineHeight: 1.4 }}>
                {v.photoMsg}
              </div>
            )}
            {v.budgetFull && (
              <div
                style={{
                  marginTop: '9px',
                  border: '1px solid #E1DACD',
                  background: '#FFFDF9',
                  borderRadius: '3px',
                  padding: '12px 13px',
                }}
              >
                <div style={{ fontSize: '12.5px', color: '#3E3930' }}>The full megabyte is spent.</div>
                <div style={{ fontSize: '11.5px', color: '#8B8375', marginTop: '4px' }}>
                  Leave one out to make room for another, or keep what you have — plenty of good profiles are
                  two photos.
                </div>
              </div>
            )}
            {v.photoCeiling && (
              <div style={{ marginTop: '9px', fontSize: '12px', color: '#8B8375' }}>
                Six is the ceiling. Every device replays every profile ever posted, so the list stays short by
                design.
              </div>
            )}
            <div style={{ fontSize: '12px', color: '#8B8375', marginTop: '10px' }}>
              Photos travel inside the post itself, not as links. A link would mean a fetch, and whoever served
              the image would learn which address looked at which person, and when — the exact correlation the
              rest of this app exists to prevent.
            </div>

            <div
              style={{
                display: 'flex',
                alignItems: 'baseline',
                justifyContent: 'space-between',
                marginTop: '22px',
              }}
            >
              <div style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.14em', color: '#8B8375' }}>
                PROMPTS
              </div>
              <div style={{ fontFamily: MONO, fontSize: '10.5px', color: '#A79E8E' }}>{v.promptSlots}</div>
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: '10px', marginTop: '9px' }}>
              {v.ePrompts.map((pr) => (
                <div
                  key={pr.key}
                  style={{
                    background: '#FFFDF9',
                    border: '1px solid #E1DACD',
                    borderRadius: '3px',
                    padding: '13px 14px',
                  }}
                >
                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'flex-start',
                      justifyContent: 'space-between',
                      gap: '10px',
                    }}
                  >
                    <div style={{ fontFamily: SERIF, fontSize: '17px', color: '#3E3930', lineHeight: 1.3 }}>
                      {pr.q}
                    </div>
                    <Hov
                      onClick={pr.drop}
                      style={{
                        flex: '0 0 auto',
                        fontSize: '11.5px',
                        color: '#8B8375',
                        cursor: 'pointer',
                        borderBottom: '1px solid #D9D2C5',
                      }}
                      hover={{ color: '#221F1B' }}
                    >
                      Swap out
                    </Hov>
                  </div>
                  <textarea
                    value={pr.a}
                    onChange={(e) => pr.onIn(e.target.value)}
                    rows={2}
                    placeholder="A sentence is plenty."
                    style={{
                      width: '100%',
                      marginTop: '9px',
                      padding: '9px 11px',
                      border: '1px solid #D9D2C5',
                      borderRadius: '2px',
                      background: '#F7F3EA',
                      fontSize: '13.5px',
                      outline: 'none',
                      resize: 'vertical',
                      fontFamily: SANS,
                    }}
                  />
                  <div
                    style={{
                      textAlign: 'right',
                      fontFamily: MONO,
                      fontSize: '10px',
                      color: '#A79E8E',
                      marginTop: '4px',
                    }}
                  >
                    {pr.count}
                  </div>
                </div>
              ))}
            </div>
            {v.canAddPrompt && (
              <Hov
                onClick={v.openPick}
                style={{
                  marginTop: '9px',
                  border: '1px dashed #C6BDAC',
                  borderRadius: '3px',
                  padding: '11px',
                  textAlign: 'center',
                  cursor: 'pointer',
                  fontSize: '13px',
                  color: '#6B6459',
                }}
                hover={{ borderColor: '#221F1B', color: '#221F1B' }}
              >
                Add a prompt
              </Hov>
            )}

            <div
              onClick={v.saveProfile}
              style={{
                height: '46px',
                marginTop: '22px',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                borderRadius: '3px',
                cursor: 'pointer',
                fontSize: '14.5px',
                fontWeight: 500,
                background: v.saveBg,
                color: '#FFFDF9',
                border: `1px solid ${v.saveBg}`,
              }}
            >
              Publish update
            </div>
            <div style={{ fontSize: '12px', color: '#8B8375', marginTop: '10px' }}>
              This posts a new version to the board. Earlier versions stay readable there.
            </div>
          </div>
        )}
      </div>
      </div>
    </div>
  );
}
