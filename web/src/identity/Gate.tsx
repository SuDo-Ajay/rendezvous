import { MONO, SERIF, type Vals } from "../derive";
import { Hov } from "../ui";

/**
 * No identity on this device.
 *
 * Nothing has been created yet and nothing will be until one of these is
 * chosen: generating a key for somebody who came here to restore would put a
 * registration on the board for an identity they never wanted.
 */
export default function Gate({ v }: { v: Vals }) {
  return (
    <div
      style={{
        position: "fixed",
        inset: 0,
        background: "#EFEBE3",
        zIndex: 50,
        overflow: "auto",
        display: "flex",
        alignItems: "flex-start",
        justifyContent: "center",
        padding: "40px 20px",
      }}
    >
      <div style={{ width: "560px", maxWidth: "100%", margin: "auto 0" }}>
        <div
          style={{
            fontFamily: MONO,
            fontSize: "10.5px",
            letterSpacing: ".16em",
            color: "#8B8375",
          }}
        >
          RENDEZVOUS
        </div>
        <div
          style={{
            fontFamily: SERIF,
            fontSize: "40px",
            lineHeight: 1.1,
            marginTop: "10px",
          }}
        >
          Nothing here knows you yet.
        </div>
        <div
          style={{
            fontSize: "14px",
            color: "#6B6459",
            marginTop: "12px",
            maxWidth: "470px",
          }}
        >
          There are no accounts. An identity is a key held on your device and
          written down in words. No server has a copy, so no server can hand it
          back.
        </div>

        <Hov
          onClick={v.createIdentity}
          style={{
            marginTop: "26px",
            background: "#FFFDF9",
            border: "1px solid #221F1B",
            borderRadius: "4px",
            padding: "19px 21px",
            cursor: "pointer",
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: "16px",
          }}
          hover={{ background: "#F2EDE3" }}
        >
          <div>
            <div style={{ fontSize: "16px", fontWeight: 500 }}>
              Create a new identity
            </div>
            <div
              style={{ fontSize: "12.5px", color: "#6B6459", marginTop: "4px" }}
            >
              Generated here, on this device. You will be shown 24 words to
              keep.
            </div>
          </div>
          <div style={{ fontFamily: MONO, fontSize: "13px", color: "#8B8375" }}>
            →
          </div>
        </Hov>

        <Hov
          onClick={v.goRestore}
          style={{
            marginTop: "12px",
            background: "transparent",
            border: "1px solid #D9D2C5",
            borderRadius: "4px",
            padding: "19px 21px",
            cursor: "pointer",
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: "16px",
          }}
          hover={{ borderColor: "#221F1B", background: "#FFFDF9" }}
        >
          <div>
            <div style={{ fontSize: "16px", fontWeight: 500 }}>
              I have a recovery phrase
            </div>
            <div
              style={{ fontSize: "12.5px", color: "#6B6459", marginTop: "4px" }}
            >
              24 words from another device. Your profile, decisions and matches
              come back from the board.
            </div>
          </div>
          <div style={{ fontFamily: MONO, fontSize: "13px", color: "#8B8375" }}>
            →
          </div>
        </Hov>
      </div>
    </div>
  );
}
