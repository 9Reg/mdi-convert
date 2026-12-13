# Experiment: rewrite the dates in a qpdf --qdf text file: zone-less Created, Modified with offset.
import re, sys
b = open(sys.argv[1], "rb").read()
b = b.replace(b"/CreationDate (D:20050301102231Z)", b"/CreationDate (D:20050301102231)")
b = b.replace(b"/ModDate (D:20050301102231Z)", b"/ModDate (D:20261122140509+01'00)")
b = b.replace(b"<xmp:CreateDate>2005-03-01T10:22:31Z</xmp:CreateDate>", b"<xmp:CreateDate>2005-03-01T10:22:31</xmp:CreateDate>")
b = b.replace(b"<xmp:ModifyDate>2005-03-01T10:22:31Z</xmp:ModifyDate>", b"<xmp:ModifyDate>2026-11-22T14:05:09+01:00</xmp:ModifyDate>")
b = b.replace(b"<xmp:MetadataDate>2005-03-01T10:22:31Z</xmp:MetadataDate>", b"<xmp:MetadataDate>2026-11-22T14:05:09+01:00</xmp:MetadataDate>")
open(sys.argv[2], "wb").write(b)
