/*
  Arkwren's own rules. Each one has a synthetic sample that must match and
  ordinary files that must not, in crates/security/tests/own_rules.rs.
*/

rule Arkwren_EICAR_Test_File
{
    meta:
        author = "Soflution"
        description = "The EICAR anti-malware test file: harmless, made to check a scanner works"
        reference = "https://www.eicar.org/download-anti-malware-testfile/"
    strings:
        // The start of the 68-byte test string, in hex so that this file is
        // not itself a test file.
        $start = { 58 35 4F 21 50 25 40 41 50 5B 34 5C 50 5A 58 35 34 28 50 5E 29 }
        $name = "EICAR-STANDARD-ANTIVIRUS-TEST-FILE!"
    condition:
        $start at 0 and $name and filesize <= 128
}
