#include <Python.h>
#include <math.h>

/* Adds up numbers from anything that can be iterated over, with little rounding error. */
static PyObject *total(PyObject *module, PyObject *arg) {
    double sum = 0, rest = 0;
    PyObject *it = PyObject_GetIter(arg), *item;
    if (!it) return NULL;
    while ((item = PyIter_Next(it))) {
        double v = PyFloat_AsDouble(item), t;
        Py_DECREF(item);
        if (PyErr_Occurred()) { Py_DECREF(it); return NULL; }
        if (v < 0) { PyErr_Format(PyExc_ValueError, "a weight of %d is impossible", (int)v); Py_DECREF(it); return NULL; }
        t = sum + v;
        rest += fabs(sum) >= fabs(v) ? (sum - t) + v : (v - t) + sum;
        sum = t;
    }
    Py_DECREF(it);
    return PyErr_Occurred() ? NULL : PyFloat_FromDouble(sum + rest);
}
static PyMethodDef methods[] = {{"total", total, METH_O, "The sum of weights."}, {NULL, NULL, 0, NULL}};
static struct PyModuleDef module = {PyModuleDef_HEAD_INIT, "_weigh", NULL, 0, methods};
PyMODINIT_FUNC PyInit__weigh(void) { return PyModuleDef_Init(&module); }
