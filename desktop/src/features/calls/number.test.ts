import assert from "node:assert/strict";
import { test } from "node:test";

import { dialled, sameNumber, writtenAs } from "./number.ts";

const contacts = ["555-0100", "+39 333 123 4567", "(02) 1234.5678", "555 0100"];
const written = writtenAs(contacts);

test("a number reads the same wherever it comes from, with its country's code and spaces", () => {
  for (const number of ["+393331234567", "00393331234567", "+39 333 1234567", "+39 (333) 123-4567"]) assert.equal(written(number), "+39 333 123 4567", number);
  assert.equal(written("+442079460018"), "+44 20 7946 0018");
});

test("one without its country's code is taken for one of the phone's country", () => {
  const italian = writtenAs(contacts, "IT");
  assert.equal(italian("3331234567"), "+39 333 123 4567");
  assert.equal(italian("(02) 1234.5678"), "+39 02 1234 5678");
  assert.equal(written("3331234567"), "3331234567");
  assert.equal(writtenAs([], "??")("3331234567"), "3331234567");
});

test("what no country would call a number reads as the contacts write it", () => {
  assert.equal(written("5550100"), "555-0100");
  assert.equal(written("0212345678"), "(02) 1234.5678");
});

test("short numbers, codes and names stay as they are", () => {
  for (const other of ["187", "45454", "*123#", "5550100,2", "3331234567,2", "Poste", "Poste 3331234567", "Unknown caller", ""]) assert.equal(writtenAs(contacts, "IT")(other), other);
});

test("what is copied of a number has no spaces", () => {
  assert.equal(dialled(written("+393331234567")), "+393331234567");
  assert.equal(dialled("(02) 1234.5678"), "0212345678");
});

test("a number is the same with and without its country's code, and a short one only as it is", () => {
  assert.ok(sameNumber("+39 333 123 4567", "3331234567"));
  assert.ok(sameNumber("0039 333 123 4567", "+393331234567"));
  assert.ok(sameNumber("+44 20 7946 0018", "020 7946 0018"));
  assert.ok(!sameNumber("+39 333 123 4567", "+39 333 123 4568"));
  assert.ok(!sameNumber("4567", "+39 333 123 4567"));
  assert.ok(sameNumber("Intesa", "Intesa"));
});
