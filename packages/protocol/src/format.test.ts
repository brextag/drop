import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  buildQrPayload,
  DEFAULT_PORT,
  formatBytes,
  formatEta,
  formatSpeed,
  generateSubnetIps,
  getSubnetPrefix,
  parseQrPayload,
} from "./index.js";

describe("format utilities", () => {
  it("formats byte sizes cleanly", () => {
    assert.equal(formatBytes(0), "0 B");
    assert.equal(formatBytes(-5), "0 B");
    assert.equal(formatBytes(512), "512 B");
    assert.equal(formatBytes(1024), "1.00 KB");
    assert.equal(formatBytes(15 * 1024 * 1024), "15.0 MB");
    assert.equal(formatBytes(2.5 * 1024 * 1024 * 1024), "2.50 GB");
  });

  it("formats transfer speeds and ETAs", () => {
    assert.equal(formatSpeed(0), "0 B/s");
    assert.equal(formatSpeed(10 * 1024 * 1024), "10.0 MB/s");
    assert.equal(formatEta(0, 100), "0s");
    assert.equal(formatEta(1000, 0), "—");
    assert.equal(formatEta(500, 100), "5s");
    assert.equal(formatEta(125, 1), "2m 5s");
    assert.equal(formatEta(3660, 1), "1h 1m");
  });

  it("enumerates /24 subnet IPs excluding local IP", () => {
    assert.equal(getSubnetPrefix("192.168.1.42"), "192.168.1");
    assert.equal(getSubnetPrefix("invalid"), null);
    assert.equal(getSubnetPrefix("192.168.1.999"), null);

    const ips = generateSubnetIps("192.168.1.42");
    assert.equal(ips.length, 253);
    assert.ok(ips.includes("192.168.1.1"));
    assert.ok(ips.includes("192.168.1.254"));
    assert.ok(!ips.includes("192.168.1.42"));
    assert.deepEqual(generateSubnetIps("bad"), []);
  });
});

describe("QR payload codec", () => {
  it("round-trips full drop://connect URI", () => {
    const uri = buildQrPayload({
      ip: "192.168.0.25",
      port: 53318,
      alias: "Alex's MacBook Pro",
      id: "abc-123",
    });
    assert.ok(uri.startsWith("drop://connect?"));
    assert.deepEqual(parseQrPayload(uri), {
      ip: "192.168.0.25",
      port: 53318,
      alias: "Alex's MacBook Pro",
      id: "abc-123",
    });
  });

  it("parses raw IP, IP:port, and http URLs", () => {
    assert.deepEqual(parseQrPayload("10.0.0.5"), { ip: "10.0.0.5", port: DEFAULT_PORT });
    assert.deepEqual(parseQrPayload("10.0.0.5:53320"), { ip: "10.0.0.5", port: 53320 });
    assert.deepEqual(parseQrPayload("http://172.16.0.10:53317/"), {
      ip: "172.16.0.10",
      port: 53317,
    });
  });

  it("rejects malformed QR payloads", () => {
    assert.equal(parseQrPayload(""), null);
    assert.equal(parseQrPayload("drop://wrong?ip=192.168.1.1&port=53317"), null);
    assert.equal(parseQrPayload("drop://connect?ip=999.1.1.1&port=53317"), null);
    assert.equal(parseQrPayload("drop://connect?ip=192.168.1.1&port=99999"), null);
    assert.equal(parseQrPayload("not-an-ip:53317"), null);
  });
});
