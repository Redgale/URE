from setuptools import Extension, setup

setup(ext_modules=[Extension("inventory._weigh", ["src/inventory/_weigh.c"])])
